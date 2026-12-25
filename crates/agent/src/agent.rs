//! The agent's state: configuration, store, server client, scanner, settings, and the
//! helpers the flows in [`crate::sync`] share (packages, snapshots, the game's prefix).

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
};

use spielstand_core::plan::SyncMode;
use spielstand_protocol::{AgentSettings, ForeignSync, GameProblem, SaveMode, Trigger, VersionMeta};

use crate::{
    client::Client,
    config::{AgentConfig, Dirs},
    disk,
    engine::{Scanner, normalize_title},
    expiry, foreign,
    hashes::Hashes,
    held_back::HeldBack,
    prefixes,
    settings::{self, Sources},
    status::{self, Feed},
    store::Store,
    sync::Ui,
};

#[derive(Clone)]
pub struct Agent {
    pub dirs: Dirs,
    pub config: AgentConfig,
    pub store: Store,
    pub client: Client,
    pub scanner: Arc<dyn Scanner>,
    pub ui: Arc<dyn Ui>,
    pub settings: Arc<RwLock<AgentSettings>>,
    pub sources: Sources,
    /// Why a game could not be loaded or backed up here, until it can.
    pub problems: Arc<Mutex<BTreeMap<String, GameProblem>>>,
    /// How often in a row each game's backup failed, see [`crate::unclear`].
    pub(crate) failures: Arc<Mutex<BTreeMap<String, u32>>>,
    /// Poked when saves appeared in a new place (a game's first state, a load): the file
    /// watcher sets itself up again.
    pub places_changed: Arc<tokio::sync::Notify>,
    /// What the person at the PC sees of the agent (the tray icon).
    pub status: Feed,
    /// The hashes of save files that did not change, for the catch-up.
    pub(crate) hashes: Arc<Hashes>,
    /// One lock per game, see [`Agent::lock_game`].
    pub(crate) games_in_work: Arc<Mutex<BTreeMap<String, Arc<tokio::sync::Mutex<()>>>>>,
    /// The games' install folders once they were read, see [`Agent::installs`].
    pub(crate) installs: Arc<Mutex<Option<InstallDirs>>>,
    /// How long a game's start waits for another process that works on its saves.
    pub launch_wait: std::time::Duration,
    /// How long one transfer may take in all; `None`: as long as it moves.
    pub(crate) transfer_limit: Option<std::time::Duration>,
    /// The games whose open conflict the person was told about, see [`Agent::announce_conflict`].
    pub(crate) conflicts_told: Arc<Mutex<BTreeSet<String>>>,
    /// The games not loaded because another program syncs the folder they go to.
    pub(crate) held_back: Arc<Mutex<BTreeMap<String, HeldBack>>>,
    /// Shared by the writes under way, see [`Agent::no_write_under_way`].
    pub(crate) writes: Arc<tokio::sync::RwLock<()>>,
    /// Held while the scanner is configured, so that what was read last is what counts.
    pub(crate) configuring: Arc<Mutex<()>>,
}

/// The games Laufzeit has with a prefix: by the manifest's titles, and by their names normalized.
pub(crate) struct Library {
    titles: BTreeSet<String>,
    names: BTreeSet<String>,
}

/// Games with a folder each is installed in.
pub type InstallDirs = Vec<(String, PathBuf)>;

pub(crate) fn sync_mode(mode: SaveMode) -> SyncMode {
    match mode {
        SaveMode::Sync => SyncMode::Sync,
        SaveMode::Backup => SyncMode::Backup,
    }
}

impl Agent {
    pub fn new(
        dirs: Dirs,
        config: AgentConfig,
        store: Store,
        client: Client,
        scanner: Arc<dyn Scanner>,
        ui: Arc<dyn Ui>,
        sources: Sources,
    ) -> Self {
        let agent = Self {
            settings: Arc::new(RwLock::new(settings::load(&dirs))),
            dirs,
            config,
            store,
            client,
            scanner,
            ui,
            sources,
            problems: Arc::default(),
            failures: Arc::default(),
            places_changed: Arc::default(),
            status: Feed::default(),
            hashes: Arc::default(),
            games_in_work: Arc::default(),
            installs: Arc::default(),
            launch_wait: crate::gate::LAUNCH_WAIT,
            transfer_limit: None,
            conflicts_told: Arc::default(),
            held_back: Arc::default(),
            writes: Arc::default(),
            configuring: Arc::default(),
        };
        agent.configure_scanner();
        agent
    }

    pub(crate) fn cached(&self, id: &str) -> PathBuf {
        self.dirs.cache().join(format!("{id}.tar.zst"))
    }

    /// The settings, with each game under the name it goes by (see `names`).
    pub fn settings(&self) -> AgentSettings {
        settings::under_names(self.settings_as_sent(), |name| self.scanner.goes_by(name))
    }

    /// The settings under the names the server has.
    pub(crate) fn settings_as_sent(&self) -> AgentSettings {
        self.settings.read().unwrap().clone()
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.scanner.anchors().home
    }

    pub fn configure_scanner(&self) {
        let _alone = self.configuring.lock().unwrap();
        let settings = self.settings_as_sent();
        settings::configure(self.scanner.as_ref(), &settings, &self.sources, &self.home());
    }

    /// Laufzeit's library and the game folders change while the service runs (a game added or moved);
    /// what is backed up and loaded next goes by them as they are now. Little work when they did not
    /// change.
    pub(crate) async fn look_at_prefixes(&self) {
        let agent = self.clone();
        let look = move || {
            // Laufzeit writes it right now: half a library would take the games' prefixes away.
            if !agent.sources.is_laufzeit_unreadable() {
                agent.configure_scanner();
            }
        };
        if let Err(e) = tokio::task::spawn_blocking(look).await {
            tracing::warn!("looking at the prefixes: {e}");
        }
    }

    /// New settings from the server: kept on disk, the scanner looks in the new places.
    /// Takes new settings; whether they differ from the ones in effect.
    pub fn apply_settings(&self, settings: AgentSettings) -> bool {
        if *self.settings.read().unwrap() == settings {
            return false;
        }
        if let Err(e) = settings::save(&self.dirs, &settings) {
            tracing::warn!("keeping settings: {e:#}");
        }
        *self.settings.write().unwrap() = settings;
        self.configure_scanner();
        true
    }

    /// Fetches the settings, if the server is there.
    pub async fn refresh_settings(&self) {
        if let Ok(settings) = self.client.settings().await {
            self.apply_settings(settings);
        }
    }

    pub fn configured_mode(&self, game: &str) -> SaveMode {
        settings::mode_of(&self.settings(), game)
    }

    /// The mode in effect: while another program still syncs a game's saves, Spielstand only
    /// backs them up, so two programs never write the same file; a custom game this device
    /// proposed is only backed up until it is taken over in the web UI.
    pub fn effective_mode(&self, game: &str) -> (SaveMode, Option<ForeignSync>) {
        self.mode_with(game, &self.scanner.save_files(game).unwrap_or_default())
    }

    /// The mode in effect for reports, which run often: judged by the places known.
    pub fn reported_mode(&self, game: &str) -> (SaveMode, Option<ForeignSync>) {
        let files = self.scanner.save_places(game);
        let holding_back = files.is_empty().then(|| self.holding_back(game)).flatten();
        match holding_back {
            Some(foreign) => self.mode_under(game, Some(foreign)),
            None => self.mode_with(game, &files),
        }
    }

    pub(crate) fn mode_with(&self, game: &str, files: &[PathBuf]) -> (SaveMode, Option<ForeignSync>) {
        self.mode_under(game, foreign::check(files, self.sources.stellwerk_installed()))
    }

    fn mode_under(&self, game: &str, foreign: Option<ForeignSync>) -> (SaveMode, Option<ForeignSync>) {
        let proposed = settings::is_proposed(&self.settings(), game);
        let mode = match (self.configured_mode(game), &foreign) {
            (SaveMode::Sync, Some(f)) if !f.excluded => SaveMode::Backup,
            (SaveMode::Sync, _) if proposed => SaveMode::Backup,
            (mode, _) => mode,
        };
        (mode, foreign)
    }

    pub fn problem(&self, game: &str) -> Option<GameProblem> {
        self.problems.lock().unwrap().get(game).cloned()
    }

    pub(crate) fn set_problem(&self, game: &str, problem: Option<GameProblem>) {
        let mut problems = self.problems.lock().unwrap();
        match problem {
            Some(p) => problems.insert(game.to_string(), p),
            None => problems.remove(game),
        };
    }

    /// Reads what the status shows from the store: the outbox and the games synced last.
    pub async fn refresh_status(&self) {
        let outbox = self.store.pending_games().await.unwrap_or_default();
        let recent = self.store.recent(RECENT_GAMES).await.unwrap_or_default();
        self.status.update(|s| {
            s.outbox = status::outbox(outbox.iter().map(String::as_str));
            s.recent = recent
                .into_iter()
                .map(|(game, at)| (game, at.with_timezone(&chrono::Local).naive_local()))
                .collect();
        });
    }

    /// Whether the game's base was dropped because the server refused it (see
    /// [`Store::forget_refused`]): its files must be packed again.
    pub(crate) async fn needs_repack(&self, game: &str) -> anyhow::Result<bool> {
        Ok(self
            .store
            .base(game)
            .await?
            .is_some_and(|b| b.content_hash.is_empty()))
    }

    pub(crate) async fn blob_for(&self, meta: &VersionMeta) -> anyhow::Result<PathBuf> {
        let path = self.cached(&meta.id);
        expiry::keep(&path);
        let fine = tokio::fs::try_exists(&path).await? && {
            let p = path.clone();
            tokio::task::spawn_blocking(move || spielstand_core::pack::sha256_file(&p))
                .await?
                .is_ok_and(|sha| sha == meta.blob_sha256)
        };
        if !fine {
            self.in_time(self.client.download(&meta.id, &path)).await?;
        }
        self.note_kept(meta);
        Ok(path)
    }

    pub(crate) async fn snapshot(
        &self,
        game: &str,
        trigger: Trigger,
        seconds: Option<u64>,
    ) -> anyhow::Result<Option<VersionMeta>> {
        let is_new_here = self.store.base(game).await?.is_none();
        self.learn_file_names(game, None).await?;
        // Finding, reading and packing the files takes as long as the save is large: on a thread
        // that may block.
        let (agent, g) = (self.clone(), game.to_string());
        let runtime = tokio::runtime::Handle::current();
        let made = tokio::task::spawn_blocking(move || {
            runtime.block_on(disk::snapshot(
                &agent.dirs,
                &agent.store,
                agent.scanner.as_ref(),
                &agent.config.device_id,
                &g,
                trigger,
                seconds,
            ))
        })
        .await
        .unwrap_or_else(|e| match e.try_into_panic() {
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(e) => Err(e.into()),
        });
        match &made {
            Ok(_) => self.backup_works(game),
            Err(e) => self.backup_failed(game, e),
        }
        // A new version waits in the outbox: offline no flush follows to show it
        if matches!(made, Ok(Some(_))) {
            // Not before: the watcher looks at once, and only at the games known by then.
            if is_new_here {
                self.places_changed.notify_one();
            }
            self.refresh_status().await;
        }
        made
    }

    /// A game is here when a launcher has it installed, Laufzeit has it in its library or a
    /// prefix was chosen for it: only then does a state from another PC belong on this disk.
    pub fn installed_here(&self, game: &str, installed: &BTreeSet<String>) -> bool {
        self.is_here(game, installed, &self.laufzeit_library())
    }

    pub(crate) fn is_here(&self, game: &str, installed: &BTreeSet<String>, library: &Library) -> bool {
        // A Switch game is here when an emulator is: its save goes into the profile's folder
        // even before the game was started (Ryujinx says what it needs instead).
        if let Some(place) = self.scanner.emulator_place(game) {
            return !matches!(place, Err(GameProblem::NoPrefix));
        }
        installed.contains(game)
            || self.settings().prefix_choices.contains_key(game)
            || library.titles.contains(game)
            || library.names.contains(&normalize_title(game))
    }

    /// Those of `games` that are here, see [`Agent::installed_here`]. Laufzeit's library is read
    /// once for all of them.
    pub fn all_installed_here<'a>(
        &self,
        games: impl IntoIterator<Item = &'a String>,
        installed: &BTreeSet<String>,
    ) -> Vec<String> {
        let library = self.laufzeit_library();
        games
            .into_iter()
            .filter(|g| self.is_here(g, installed, &library))
            .cloned()
            .collect()
    }

    pub(crate) fn laufzeit_library(&self) -> Library {
        let games = self.sources.laufzeit_games().unwrap_or_default();
        let here = || games.iter().filter(|g| prefixes::is_wine_prefix(&g.prefix));
        Library {
            titles: here().filter_map(|g| self.scanner.find_title(&g.name)).collect(),
            names: here().map(|g| normalize_title(&g.name)).collect(),
        }
    }

    /// The games to keep in step: the ones this device knows, and the ones with a state on the
    /// server that are installed here but have no saves yet (a new PC, a fresh install).
    pub async fn games_to_follow(&self) -> Vec<String> {
        let heads = self.heads().await;
        let tracked = self.store.tracked_games().await.unwrap_or_default();
        let mut games: Vec<String> = tracked.iter().map(|g| self.scanner.goes_by(g)).collect();
        if let Ok(heads) = heads {
            let agent = self.clone();
            let here = tokio::task::spawn_blocking(move || {
                let installed = agent.scanner.installed_games();
                agent.all_installed_here(heads.heads.keys(), &installed)
            })
            .await
            .unwrap_or_default();
            games.extend(here);
        }
        games.sort();
        games.dedup();
        games
    }

    /// Whether `game`, which has a state on the server, is among [`Agent::games_to_follow`].
    pub async fn follows_game(&self, game: &str) -> bool {
        if matches!(self.store.base(game).await, Ok(Some(_))) {
            return true;
        }
        let (agent, game) = (self.clone(), game.to_string());
        let is_here = move || agent.installed_here(&game, &agent.scanner.installed_games());
        tokio::task::spawn_blocking(is_here).await.unwrap_or_default()
    }

    /// Install folders to recognise running games: the launchers' and Laufzeit's (the folder of
    /// each game's `.exe`, under the manifest's name for it).
    pub fn install_dirs(&self) -> InstallDirs {
        let mut dirs = self.scanner.install_dirs();
        for game in self.sources.laufzeit_games().unwrap_or_default() {
            let Some(folder) = game.exe.parent().filter(|f| f.components().count() > 1) else {
                continue;
            };
            let name = self.scanner.find_title(&game.name).unwrap_or(game.name.clone());
            dirs.push((name, folder.to_path_buf()));
        }
        dirs
    }
}

/// How many games the status lists as synced lately.
const RECENT_GAMES: u32 = 5;
