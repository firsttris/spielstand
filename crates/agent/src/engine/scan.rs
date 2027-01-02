//! Ludusavi as the agent's `Scanner`.

use std::{
    collections::BTreeMap, io, ops::ControlFlow, path::PathBuf, sync::atomic::Ordering, time::Instant,
};

use ludusavi::resource::manifest::Game;
use spielstand_core::portable::Anchors;
use spielstand_protocol::CustomGame;

use crate::{listings::Listings, lookup::OddName, pace::Pace};

use super::{
    BACKGROUND_PERCENT, Ludusavi, Scanner, UsedNames, config_files::is_config, normalize_title,
    shortcuts::start_dirs, store_key,
};

/// `C:\\` on a Windows PC, nearly always.
fn system_drive() -> Option<PathBuf> {
    cfg!(windows).then(|| {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        PathBuf::from(format!("{drive}\\"))
    })
}

impl Scanner for Ludusavi {
    fn anchors(&self) -> Anchors {
        let mut roots: Vec<(String, PathBuf)> = self
            .found_roots()
            .iter()
            .filter_map(|r| Some((store_key(r.store()), r.path().as_std_path_buf().ok()?)))
            .collect();
        roots.extend(
            self.game_folders
                .read()
                .unwrap()
                .iter()
                .map(|f| ("games".to_string(), f.clone())),
        );
        Anchors {
            home: dirs::home_dir().unwrap_or_default(),
            roots,
            windows: system_drive(),
        }
    }

    fn save_files(&self, game: &str) -> io::Result<Vec<PathBuf>> {
        self.files_of(game, false)
    }

    fn save_files_for_deciding(&self, game: &str) -> io::Result<Vec<PathBuf>> {
        self.files_of(game, true)
    }

    fn save_places(&self, game: &str) -> Vec<PathBuf> {
        self.places
            .recall(game, Instant::now())
            .unwrap_or_else(|| self.save_files_for_deciding(game).unwrap_or_default())
    }

    fn begin_pass(&self) {
        self.passes.lock().unwrap().open += 1;
    }

    fn end_pass(&self) {
        let mut passes = self.passes.lock().unwrap();
        passes.open = passes.open.saturating_sub(1);
        if passes.open == 0 {
            passes.wine = None;
        }
    }

    fn games_with_saves(&self) -> Vec<String> {
        // The service; a command opened it just now.
        if self.pool.is_some() {
            self.renew_manifest();
        }
        self.notice_installs();
        let all = || {
            let mut pace = self.pool.as_ref().map(|_| Pace::percent(BACKGROUND_PERCENT));
            let known = self.known();
            let games: Vec<&Game> = known.manifest.0.values().collect();
            let mut rest = known.manifest.0.iter().peekable();
            let mut found: Vec<String> = vec![];
            // After a wait the rest is looked through anew: the game that ran may have made
            // folders that the listings and the Wine prefixes' index taken before do not show.
            while rest.peek().is_some() {
                self.look(&games, Some(&Listings::default()), false, |lookup| {
                    for (name, game) in rest.by_ref() {
                        let mut any = false;
                        lookup.visit(name, game, |file| {
                            // One with an odd name is one: backing up says what is wrong with it.
                            any = file.map_or_else(|e| OddName::is_in(&e), |_| true);
                            match any {
                                true => ControlFlow::Break(()),
                                false => ControlFlow::Continue(()),
                            }
                        });
                        if any {
                            found.push(name.clone());
                        }
                        if let Some(pace) = &mut pace {
                            pace.breathe();
                        }
                        if self.wait_while_paused() {
                            break;
                        }
                    }
                });
            }
            found.sort();
            found
        };
        self.in_pool(all)
    }

    fn pause(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    fn steam_cloud(&self, game: &str) -> bool {
        self.known().manifest.0.get(game).is_some_and(|g| g.cloud.steam)
    }

    fn game_for_steam_app(&self, app_id: u32) -> Option<String> {
        self.known().steam_ids.get(&app_id).cloned()
    }

    /// Asked for now and then by the service (`daemon::watch_processes`): that is when a game
    /// installed since is noticed.
    fn install_dirs(&self) -> Vec<(String, PathBuf)> {
        self.notice_installs();
        let launchers = self.launchers();
        let roots = self.launcher_roots();
        let mut out = BTreeMap::new();
        for name in self.known().manifest.0.keys() {
            for root in &roots {
                for found in launchers.get_game(root, name) {
                    if let Some(dir) = found.install_dir.as_ref().and_then(|d| d.as_std_path_buf().ok()) {
                        out.insert(dir, name.clone());
                    }
                }
            }
        }
        out.into_iter().map(|(dir, name)| (name, dir)).collect()
    }

    fn shortcut_dirs(&self) -> Vec<(String, PathBuf)> {
        start_dirs(&self.steam_shortcuts.get())
    }

    fn configure(
        &self,
        wine_prefixes: Vec<PathBuf>,
        game_folders: Vec<PathBuf>,
        own_prefixes: BTreeMap<String, PathBuf>,
    ) {
        let changed = self.later_roots.look() | (*self.wine_prefixes.read().unwrap() != wine_prefixes);
        *self.wine_prefixes.write().unwrap() = wine_prefixes;
        *self.game_folders.write().unwrap() = game_folders;
        *self.own_prefixes.write().unwrap() = own_prefixes;
        if changed {
            self.refresh();
        }
    }

    fn own_prefix(&self, game: &str) -> Option<PathBuf> {
        self.own_prefixes
            .read()
            .unwrap()
            .get(&normalize_title(game))
            .cloned()
    }

    fn find_title(&self, name: &str) -> Option<String> {
        let known = self.known();
        known
            .title_finder
            .find_one_by_normalized_name(name)
            .or_else(|| known.title_finder.find_one_by_name(name))
    }

    fn set_custom_games(&self, games: &[CustomGame]) {
        self.use_custom_games(games);
    }

    fn is_shortcut(&self, game: &str) -> bool {
        self.steam_shortcuts.get().get(game).is_some()
    }

    fn use_names(&self, used: UsedNames) -> bool {
        Ludusavi::use_names(self, used)
    }

    fn goes_by(&self, name: &str) -> String {
        self.known()
            .keys
            .get(name)
            .map_or(name, String::as_str)
            .to_string()
    }

    fn lists_saves(&self, game: &str) -> bool {
        self.known()
            .manifest
            .0
            .get(game)
            .is_some_and(|g| !g.files.is_empty())
    }

    fn is_config(&self, game: &str, portable: &str) -> bool {
        let known = self.known();
        let game = known.manifest.0.get(game);
        game.is_some_and(|game| is_config(game, portable))
    }

    fn in_manifest(&self, game: &str) -> bool {
        self.base.read().unwrap().0.contains_key(game)
    }
}
