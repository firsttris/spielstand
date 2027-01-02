//! The fake disk the tests and the simulation run against.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use spielstand_core::portable::Anchors;

use super::{Scanner, normalize_title};

/// A disk made of plain folders: `games[name]` lists the folders that hold its saves;
/// `profile_saves[name]` is a folder inside every Wine profile of every configured prefix
/// (`AppData/Roaming/Hades` → `<prefix>/drive_c/users/*/AppData/Roaming/Hades`), the way
/// Ludusavi looks into a Wine root.
#[derive(Default)]
pub struct FakeScanner {
    pub anchors: Anchors,
    pub games: BTreeMap<String, Vec<PathBuf>>,
    pub profile_saves: BTreeMap<String, String>,
    pub steam_cloud: Vec<String>,
    /// The names of files that are settings, in any game.
    pub config_files: Vec<String>,
    /// Where games are installed, to recognise a running one.
    pub install_dirs: Vec<(String, PathBuf)>,
    /// Games it knows that are not installed here; the others are.
    pub not_installed: Vec<String>,
    pub wine_prefixes: RwLock<Vec<PathBuf>>,
    pub game_folders: RwLock<Vec<PathBuf>>,
    pub own_prefixes: RwLock<BTreeMap<String, PathBuf>>,
    /// How long looking through the disk takes (a real one with many games takes minutes).
    pub scan_time: std::time::Duration,
    /// How often the disk was looked through as a whole.
    pub full_scans: Arc<std::sync::atomic::AtomicUsize>,
    /// How often one game's saves were looked for on the disk, not among the places known.
    pub looked: Arc<std::sync::atomic::AtomicUsize>,
    /// The passes open now.
    pub passes: Arc<std::sync::atomic::AtomicUsize>,
    /// Whether looking through the disk waits.
    pub paused: Arc<std::sync::atomic::AtomicBool>,
    /// Asked at every look for one game's saves whether the process dies there.
    pub dies: Dies,
}

/// Says when the process of an agent dies: unlike an error, that leaves everything as it is.
pub type Dies = Arc<std::sync::Mutex<Option<Box<dyn FnMut() -> bool + Send>>>>;

impl FakeScanner {
    fn profile_dirs(&self, game: &str) -> Vec<PathBuf> {
        let Some(rel) = self.profile_saves.get(game) else {
            return vec![];
        };
        let mut out = vec![];
        for prefix in self.wine_prefixes.read().unwrap().iter() {
            let Ok(users) = std::fs::read_dir(prefix.join("drive_c/users")) else {
                continue;
            };
            for user in users.flatten() {
                out.push(user.path().join(rel));
            }
        }
        out
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

impl Scanner for FakeScanner {
    fn anchors(&self) -> Anchors {
        let mut anchors = self.anchors.clone();
        anchors.roots.extend(
            self.game_folders
                .read()
                .unwrap()
                .iter()
                .map(|f| ("games".to_string(), f.clone())),
        );
        anchors
    }
    fn save_files(&self, game: &str) -> std::io::Result<Vec<PathBuf>> {
        let dies = self.dies.lock().unwrap().as_mut().is_some_and(|dies| dies());
        if dies {
            // Without a message: nothing is wrong with the test.
            std::panic::resume_unwind(Box::new("the process died"));
        }
        self.looked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(self.save_places(game))
    }
    fn save_places(&self, game: &str) -> Vec<PathBuf> {
        let mut out = vec![];
        for dir in self.games.get(game).into_iter().flatten() {
            walk(dir, &mut out);
        }
        for dir in self.profile_dirs(game) {
            walk(&dir, &mut out);
        }
        out.sort();
        out
    }
    fn save_files_for_deciding(&self, game: &str) -> std::io::Result<Vec<PathBuf>> {
        self.save_files(game)
    }
    fn begin_pass(&self) {
        self.passes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn end_pass(&self) {
        self.passes.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
    fn pause(&self, paused: bool) {
        self.paused.store(paused, std::sync::atomic::Ordering::SeqCst);
    }
    fn games_with_saves(&self) -> Vec<String> {
        self.full_scans.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(self.scan_time);
        let waits = || self.paused.load(std::sync::atomic::Ordering::SeqCst);
        // Not for good: a test that ends meanwhile would never.
        for _ in 0..500 {
            if waits() {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        let names: std::collections::BTreeSet<&String> =
            self.games.keys().chain(self.profile_saves.keys()).collect();
        names
            .into_iter()
            .filter(|g| self.save_files(g).is_ok_and(|files| !files.is_empty()))
            .cloned()
            .collect()
    }
    fn steam_cloud(&self, game: &str) -> bool {
        self.steam_cloud.iter().any(|g| g == game)
    }
    fn game_for_steam_app(&self, _app_id: u32) -> Option<String> {
        None
    }
    fn install_dirs(&self) -> Vec<(String, PathBuf)> {
        self.install_dirs.clone()
    }
    fn shortcut_dirs(&self) -> Vec<(String, PathBuf)> {
        vec![]
    }
    /// A fake disk lists the games installed on it, but for `not_installed`.
    fn installed_games(&self) -> std::collections::BTreeSet<String> {
        let mut installed: std::collections::BTreeSet<String> = self.games.keys().cloned().collect();
        installed.retain(|game| !self.not_installed.contains(game));
        installed
    }
    fn configure(
        &self,
        wine_prefixes: Vec<PathBuf>,
        game_folders: Vec<PathBuf>,
        own_prefixes: BTreeMap<String, PathBuf>,
    ) {
        *self.wine_prefixes.write().unwrap() = wine_prefixes;
        *self.game_folders.write().unwrap() = game_folders;
        *self.own_prefixes.write().unwrap() = own_prefixes;
    }
    fn own_prefix(&self, game: &str) -> Option<PathBuf> {
        self.own_prefixes
            .read()
            .unwrap()
            .get(&normalize_title(game))
            .cloned()
    }
    fn is_config(&self, _game: &str, portable: &str) -> bool {
        let name = portable.rsplit('/').next().unwrap_or_default();
        self.config_files.iter().any(|f| f == name)
    }
    fn in_manifest(&self, game: &str) -> bool {
        self.games.contains_key(game) || self.profile_saves.contains_key(game)
    }
    fn find_title(&self, name: &str) -> Option<String> {
        let wanted = normalize_title(name);
        self.games
            .keys()
            .chain(self.profile_saves.keys())
            .find(|g| normalize_title(g) == wanted)
            .cloned()
    }
}
