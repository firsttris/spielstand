//! The agent's state: configuration, store, server client, scanner, settings, and the
//! helpers the flows in [`crate::sync`] share (outbox, packages, snapshots, the game's prefix).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
};

use spielstand_core::{plan::SyncMode, portable};
use spielstand_protocol::{
    AgentSettings, ForeignSync, GameProblem, SaveMode, Trigger, UploadStatus, VersionMeta,
};

use crate::{
    client::Client,
    config::{AgentConfig, Dirs},
    disk,
    engine::{Scanner, normalize_title},
    foreign,
    hashes::Hashes,
    prefixes,
    settings::{self, Sources},
    status::{self, Feed, Work},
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
    /// Why a game could not be loaded here, until it can.
    pub problems: Arc<Mutex<BTreeMap<String, GameProblem>>>,
    /// Poked when saves appeared in a new place (a game's first state, a load): the file
    /// watcher sets itself up again.
    pub places_changed: Arc<tokio::sync::Notify>,
    /// What the person at the PC sees of the agent (the tray icon).
    pub status: Feed,
    /// The hashes of save files that did not change, for the catch-up.
    pub(crate) hashes: Arc<Hashes>,
    /// One lock per game, see [`Agent::lock_game`].
    games_in_work: Arc<Mutex<BTreeMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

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
            places_changed: Arc::default(),
            status: Feed::default(),
            hashes: Arc::default(),
            games_in_work: Arc::default(),
        };
        agent.configure_scanner();
        agent
    }

    /// Held while a flow reads and writes one game's disk and base. The file watcher, the
    /// server's pushes and the catch-up run side by side; interleaved on one game, a flow can
    /// decide on heads fetched before another one recorded a change, and fast-forward over it.
    pub(crate) async fn lock_game(&self, game: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = self
            .games_in_work
            .lock()
            .unwrap()
            .entry(game.to_string())
            .or_default()
            .clone();
        lock.lock_owned().await
    }

    pub(crate) fn cached(&self, id: &str) -> PathBuf {
        self.dirs.cache().join(format!("{id}.tar.zst"))
    }

    pub fn settings(&self) -> AgentSettings {
        self.settings.read().unwrap().clone()
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.scanner.anchors().home
    }

    pub fn configure_scanner(&self) {
        let settings = self.settings();
        settings::configure(self.scanner.as_ref(), &settings, &self.sources, &self.home());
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
        settings::mode_of(&self.settings.read().unwrap(), game)
    }

    /// The mode in effect: while another program still syncs a game's saves, Spielstand only
    /// backs them up, so two programs never write the same file; a custom game this device
    /// proposed is only backed up until it is taken over in the web UI.
    pub fn effective_mode(&self, game: &str) -> (SaveMode, Option<ForeignSync>) {
        self.mode_with(game, &self.scanner.save_files(game))
    }

    /// The mode in effect for reports, which run often: judged by the places known.
    pub fn reported_mode(&self, game: &str) -> (SaveMode, Option<ForeignSync>) {
        self.mode_with(game, &self.scanner.save_places(game))
    }

    pub(crate) fn mode_with(&self, game: &str, files: &[PathBuf]) -> (SaveMode, Option<ForeignSync>) {
        let foreign = foreign::check(files, self.sources.stellwerk_installed());
        let proposed = settings::is_proposed(&self.settings.read().unwrap(), game);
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

    /// Uploads the outbox in order; stops at the first failure (the server may be away). A
    /// package the server refuses as invalid stays in the outbox, so no save is lost, but it
    /// does not hold back the ones after it.
    pub async fn flush(&self) -> anyhow::Result<Vec<(VersionMeta, UploadStatus)>> {
        let flushed = self.upload_outbox().await;
        self.refresh_status().await;
        flushed
    }

    async fn upload_outbox(&self) -> anyhow::Result<Vec<(VersionMeta, UploadStatus)>> {
        let mut done = vec![];
        // Read anew after a refusal: it points the waiting versions of that game to its parent
        let mut queue = self.store.pending().await?.into_iter();
        while let Some(pending) = queue.next() {
            let _uploading = self.status.busy(Work::Upload(pending.meta.game.clone()));
            let outcome = match self.client.upload(&pending.meta, &pending.blob).await {
                Ok(outcome) => outcome,
                Err(e) if is_invalid_package(&e) => {
                    self.refused(&pending, &e).await?;
                    queue = self.store.pending().await?.into_iter();
                    continue;
                }
                Err(e) => return Err(e),
            };
            tokio::fs::create_dir_all(self.dirs.cache()).await?;
            let _ = tokio::fs::rename(&pending.blob, self.cached(&pending.meta.id)).await;
            self.store.confirmed(&pending.meta.id).await?;
            done.push((pending.meta, outcome.status));
        }
        Ok(done)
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

    /// The server refused a package as invalid (e.g. an older agent packed a save that changed
    /// meanwhile): it would be refused again, so it leaves the outbox for `outbox/rejected`,
    /// where nothing of it is lost. The game's next snapshot packs its files anew
    /// ([`Store::forget_refused`]); a flow that holds the game's lock does it at once.
    async fn refused(&self, pending: &crate::store::Pending, e: &anyhow::Error) -> anyhow::Result<()> {
        tracing::warn!(
            version = pending.meta.id,
            "{}: refused by the server, packing anew: {e:#}",
            pending.meta.game
        );
        let rejected = self.dirs.outbox().join("rejected");
        tokio::fs::create_dir_all(&rejected).await?;
        let _ = tokio::fs::rename(
            &pending.blob,
            rejected.join(format!("{}.tar.zst", pending.meta.id)),
        )
        .await;
        let _ = tokio::fs::write(
            rejected.join(format!("{}.json", pending.meta.id)),
            serde_json::to_vec_pretty(&pending.meta)?,
        )
        .await;
        self.store.forget_refused(&pending.meta).await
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
        let fine = tokio::fs::try_exists(&path).await? && {
            let p = path.clone();
            tokio::task::spawn_blocking(move || spielstand_core::pack::sha256_file(&p)).await??
                == meta.blob_sha256
        };
        if !fine {
            self.client.download(&meta.id, &path).await?;
        }
        Ok(path)
    }

    pub(crate) async fn snapshot(
        &self,
        game: &str,
        trigger: Trigger,
        seconds: Option<u64>,
    ) -> anyhow::Result<Option<VersionMeta>> {
        if self.store.base(game).await?.is_none() {
            self.places_changed.notify_one();
        }
        let scanner = self.scanner.clone();
        let made = disk::snapshot(
            &self.dirs,
            &self.store,
            scanner.as_ref(),
            &self.config.device_id,
            game,
            trigger,
            seconds,
        )
        .await;
        // A new version waits in the outbox: offline no flush follows to show it
        if matches!(made, Ok(Some(_))) {
            self.refresh_status().await;
        }
        made
    }

    /// The state to put back if writing fails: a fresh snapshot, or the base it equals.
    pub(crate) async fn fallback(&self, game: &str) -> anyhow::Result<Option<(VersionMeta, PathBuf)>> {
        if let Some(meta) = self.snapshot(game, Trigger::BeforeRestore, None).await? {
            let blob = self.dirs.outbox().join(format!("{}.tar.zst", meta.id));
            return Ok(Some((meta, blob)));
        }
        let Some(base) = self.store.base(game).await? else {
            return Ok(None);
        };
        let pending = self.store.pending().await?;
        if let Some(p) = pending.into_iter().find(|p| p.meta.id == base.version) {
            return Ok(Some((p.meta, p.blob)));
        }
        let meta = self.client.meta(&base.version).await?;
        let blob = self.blob_for(&meta).await?;
        Ok(Some((meta, blob)))
    }

    /// The prefix of `game` on this device, for a version with saves inside a prefix.
    pub fn prefix_for(&self, game: &str, meta: &VersionMeta) -> Result<Option<PathBuf>, GameProblem> {
        // A Switch game: the title's save folder in this device's emulator.
        if let Some(place) = self.scanner.emulator_place(game) {
            return place.map(|p| Some(p.dir));
        }
        if !meta.files.iter().any(|f| portable::is_in_prefix(&f.path)) {
            return Ok(None);
        }
        let existing = |p: PathBuf| prefixes::is_wine_prefix(&p).then_some(p);
        let current = disk::read(self.scanner.as_ref(), game)
            .ok()
            .and_then(|d| d.prefix);
        let chosen = settings::chosen_prefix(&self.settings(), game, &self.home());
        let anchors = self.scanner.anchors();
        let hinted = meta
            .prefix
            .as_deref()
            .and_then(|hint| portable::from_portable(hint, &anchors))
            .and_then(existing);
        let laufzeit = settings::laufzeit_prefixes(
            &self.sources.laufzeit_games().unwrap_or_default(),
            self.scanner.as_ref(),
            game,
        );
        prefixes::choose(prefixes::Candidates {
            current,
            chosen,
            hinted,
            laufzeit,
        })
        .map(Some)
    }

    /// A game is here when a launcher has it installed, Laufzeit has it in its library or a
    /// prefix was chosen for it: only then does a state from another PC belong on this disk.
    pub fn installed_here(&self, game: &str, installed: &std::collections::BTreeSet<String>) -> bool {
        // A Switch game is here when an emulator is: its save goes into the profile's folder
        // even before the game was started (Ryujinx says what it needs instead).
        if let Some(place) = self.scanner.emulator_place(game) {
            return !matches!(place, Err(GameProblem::NoPrefix));
        }
        if installed.contains(game) || self.settings().prefix_choices.contains_key(game) {
            return true;
        }
        let wanted = normalize_title(game);
        self.sources.laufzeit_games().unwrap_or_default().iter().any(|g| {
            prefixes::is_wine_prefix(&g.prefix)
                && (normalize_title(&g.name) == wanted
                    || self.scanner.find_title(&g.name).as_deref() == Some(game))
        })
    }

    /// The games to keep in step: the ones this device knows, and the ones with a state on the
    /// server that are installed here but have no saves yet (a new PC, a fresh install).
    pub async fn games_to_follow(&self) -> Vec<String> {
        let mut games = self.store.tracked_games().await.unwrap_or_default();
        if let Ok(heads) = self.client.heads().await {
            let scanner = self.scanner.clone();
            let installed = tokio::task::spawn_blocking(move || scanner.installed_games())
                .await
                .unwrap_or_default();
            games.extend(
                heads
                    .heads
                    .keys()
                    .filter(|g| self.installed_here(g, &installed))
                    .cloned(),
            );
        }
        games.sort();
        games.dedup();
        games
    }

    /// Install folders to recognise running games: the launchers' and Laufzeit's (the folder of
    /// each game's `.exe`, under the manifest's name for it).
    pub fn install_dirs(&self) -> Vec<(String, PathBuf)> {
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

/// The server answered 400: this package will never be accepted as it is.
fn is_invalid_package(e: &anyhow::Error) -> bool {
    e.downcast_ref::<crate::client::Refused>()
        .is_some_and(|r| r.status == 400)
}
