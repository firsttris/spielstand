//! The only place that talks to Ludusavi. Everything else sees the `Scanner` trait, so tests and
//! the simulation run against a fake disk.

use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use ludusavi::{
    path::StrictPath,
    resource::{
        config::{self, Config, Integration, Root},
        manifest::{Game, Manifest, Store},
    },
    scan::{Launchers, TitleFinder},
};
use spielstand_protocol::CustomGame;

mod fake;
mod idle;
mod manifest;
mod scan;
mod scanner;
mod shortcuts;
pub use fake::{Dies, FakeScanner};
pub use manifest::Download;
pub use scanner::{ScanPass, Scanner, normalize_title};

use idle::only_when_idle;
use shortcuts::Shortcuts;

use crate::{
    installs::{self, Fingerprint},
    listings::Listings,
    lookup::{Lookup, Wine, is_bare_prefix},
    places::Places,
    roots::LaterRoots,
};

/// How long a pass's listing of the Wine prefixes is used at most, however long the pass runs.
const SHARED_FOR: std::time::Duration = std::time::Duration::from_secs(60);

/// The passes open now, and the listing of the Wine prefixes they share: when it was made and
/// for which roots.
#[derive(Default)]
struct Passes {
    open: usize,
    wine: Option<(Instant, Vec<String>, Arc<Wine>)>,
}

fn store_key(store: ludusavi::resource::manifest::Store) -> String {
    let debug = format!("{store:?}");
    let mut chars = debug.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => debug,
    }
}

/// The manifest with the custom games added, and what is derived from it.
struct Known {
    manifest: Manifest,
    title_finder: TitleFinder,
    custom: Vec<CustomGame>,
}

/// A custom game as Ludusavi's configuration holds it (`src/resource/config.rs`, `CustomGame`);
/// `add_custom_game` in `src/resource/manifest.rs` overrides or extends a known game of the
/// same name.
fn to_ludusavi(game: &CustomGame) -> config::CustomGame {
    config::CustomGame {
        name: game.name.clone(),
        integration: if game.extend {
            Integration::Extend
        } else {
            Integration::Override
        },
        files: game.files.clone(),
        install_dir: game.install_dir.clone(),
        ..Default::default()
    }
}

pub struct Ludusavi {
    config: Config,
    /// The manifest as downloaded (with Ludusavi's own extensions), before custom games.
    base: RwLock<Manifest>,
    /// The manifest is Ludusavi's own, renewed while the service runs (see `manifest`).
    downloads: bool,
    known: RwLock<Arc<Known>>,
    app_dir: StrictPath,
    steam_shortcuts: Shortcuts,
    /// The launcher scan, and what it read then (see `installs`).
    launchers: Mutex<Option<(Fingerprint, Arc<Launchers>)>>,
    /// Held while the launchers are scanned, so that it happens once at a time; never together
    /// with `launchers`, which the full scan needs while it runs.
    launcher_scan: Mutex<()>,
    /// Counts `refresh`: a scan begun before one is not kept.
    refreshed: std::sync::atomic::AtomicU64,
    places: Places,
    steam_ids: HashMap<u32, String>,
    wine_prefixes: RwLock<Vec<PathBuf>>,
    game_folders: RwLock<Vec<PathBuf>>,
    own_prefixes: RwLock<BTreeMap<String, PathBuf>>,
    /// Where the whole manifest is looked through for the service (see `in_background`); a
    /// command uses every core.
    pool: Option<rayon::ThreadPool>,
    /// Where the launchers are scanned for the service: a thread of its own, so the install
    /// folders never wait for a full scan, which waits while a game runs.
    launcher_pool: Option<rayon::ThreadPool>,
    /// A game runs: looking through the whole manifest waits.
    paused: AtomicBool,
    later_roots: LaterRoots,
    passes: Mutex<Passes>,
}

/// How often a paused scan looks whether it may go on.
const PAUSED_CHECK: std::time::Duration = std::time::Duration::from_secs(1);

/// How much of one core the service looks through the whole manifest with, whatever else runs.
const BACKGROUND_PERCENT: u32 = 10;

impl Ludusavi {
    /// Loads Ludusavi's data below `dir` (kept apart from a Ludusavi the user may also run),
    /// updates the manifest if `download` says so, and finds the launcher roots.
    /// `SPIELSTAND_MANIFEST` names a manifest file to use instead (offline, tests).
    pub fn open(dir: &Path, download: Download) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir)?;
        *ludusavi::prelude::CONFIG_DIR.lock().unwrap() = Some(dir.to_path_buf());
        let mut config = Config::load().unwrap_or_default();
        config.add_common_roots();
        let manifest = manifest::load(&config, download)?;
        Ok(Self {
            downloads: true,
            later_roots: LaterRoots::common(config.clone()),
            ..Self::with(config, manifest, StrictPath::from(dir.to_path_buf()))
        })
    }

    pub fn with_later_roots(mut self, later: LaterRoots) -> Self {
        self.later_roots = later;
        self
    }

    pub fn with(config: Config, manifest: Manifest, app_dir: StrictPath) -> Self {
        let title_finder = TitleFinder::new(&config, &manifest, Default::default());
        let steam_shortcuts = Shortcuts::default();
        steam_shortcuts.read(
            installs::shortcuts_written(&config.expanded_roots()),
            &title_finder,
        );
        let steam_ids = manifest.map_steam_ids_to_names();
        let known = Known {
            manifest: manifest.clone(),
            title_finder,
            custom: vec![],
        };
        Self {
            config,
            base: RwLock::new(manifest),
            downloads: false,
            known: RwLock::new(Arc::new(known)),
            app_dir,
            steam_shortcuts,
            launchers: Mutex::new(None),
            launcher_scan: Mutex::new(()),
            refreshed: Default::default(),
            places: Places::default(),
            steam_ids,
            wine_prefixes: RwLock::default(),
            game_folders: RwLock::default(),
            own_prefixes: RwLock::default(),
            pool: None,
            launcher_pool: None,
            paused: AtomicBool::new(false),
            later_roots: LaterRoots::default(),
            passes: Mutex::default(),
        }
    }

    /// For the service: looking through the whole manifest (at the start, after new settings
    /// and every 6 hours, while the PC is in use) takes one thread and a small share of a core.
    pub fn in_background(mut self) -> anyhow::Result<Self> {
        // Ludusavi spreads what it does over rayon's global pool, which has every core.
        let _ = rayon::ThreadPoolBuilder::new().num_threads(1).build_global();
        let idle = |name: &'static str| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(1)
                .thread_name(move |i| format!("{name}-{i}"))
                .start_handler(|_| only_when_idle())
                .build()
        };
        self.pool = Some(idle("scan")?);
        self.launcher_pool = Some(idle("launchers")?);
        Ok(self)
    }

    /// Ludusavi's roots, with those that turned up since.
    fn found_roots(&self) -> Vec<Root> {
        let mut roots = self.config.expanded_roots();
        roots.extend(self.later_roots.get());
        roots
    }

    /// Ludusavi's roots plus one Wine root per extra prefix.
    fn roots(&self) -> Vec<Root> {
        let mut roots = self.found_roots();
        for prefix in self.wine_prefixes.read().unwrap().iter() {
            roots.push(Root::new(prefix.display().to_string(), Store::OtherWine));
        }
        roots
    }

    fn launcher_roots(&self) -> Vec<Root> {
        let mut roots = self.roots();
        roots.retain(|root| !is_bare_prefix(root));
        roots
    }

    fn known(&self) -> Arc<Known> {
        self.known.read().unwrap().clone()
    }

    /// Runs `work` where the service looks through the disk (see `in_background`).
    fn in_pool<T: Send>(&self, work: impl FnOnce() -> T + Send) -> T {
        match &self.pool {
            Some(pool) => pool.install(work),
            None => work(),
        }
    }

    fn cached_launchers(&self) -> Option<Arc<Launchers>> {
        let cached = self.launchers.lock().unwrap();
        cached.as_ref().map(|(_, launchers)| launchers.clone())
    }

    fn launchers(&self) -> Arc<Launchers> {
        if let Some(launchers) = self.cached_launchers() {
            return launchers;
        }
        let _scanning = self.launcher_scan.lock().unwrap();
        if let Some(launchers) = self.cached_launchers() {
            return launchers;
        }
        let refreshed = self.refreshed.load(Ordering::SeqCst);
        let roots = self.launcher_roots();
        let read = installs::fingerprint(&roots);
        let known = self.known();
        let games: Vec<String> = known.manifest.0.keys().cloned().collect();
        let scan = || Launchers::scan(&roots, &known.manifest, &games, &known.title_finder, None);
        let launchers = Arc::new(match &self.launcher_pool {
            Some(pool) => pool.install(scan),
            None => scan(),
        });
        if self.refreshed.load(Ordering::SeqCst) == refreshed {
            *self.launchers.lock().unwrap() = Some((read, launchers.clone()));
        }
        launchers
    }

    /// Forgets the launcher scan when a launcher installed or removed a game since, and reads Steam's
    /// non-Steam games again when Steam wrote them.
    fn notice_installs(&self) {
        self.later_roots.look();
        let written = installs::shortcuts_written(&self.found_roots());
        if self.steam_shortcuts.is_older_than(&written) {
            self.steam_shortcuts.read(written, &self.known().title_finder);
            self.places.forget();
        }
        let read = installs::fingerprint(&self.launcher_roots());
        let stale = self
            .launchers
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(then, _)| *then != read);
        if stale {
            tracing::info!("games were installed or removed, looking at the launchers again");
            self.refresh();
        }
    }

    /// Forget the launcher scan, e.g. after games were installed, and the places found with it.
    pub fn refresh(&self) {
        self.refreshed.fetch_add(1, Ordering::SeqCst);
        *self.launchers.lock().unwrap() = None;
        self.places.forget();
    }

    /// The open passes' listing of the Wine prefixes, if a pass is open.
    fn shared_wine(&self, roots: &[Root]) -> Option<Arc<Wine>> {
        let mut passes = self.passes.lock().unwrap();
        if passes.open == 0 {
            return None;
        }
        let paths: Vec<String> = roots.iter().map(|r| r.path().raw().to_string()).collect();
        if let Some((at, then, wine)) = &passes.wine
            && at.elapsed() < SHARED_FOR
            && *then == paths
        {
            return Some(wine.clone());
        }
        let wine = Arc::new(Wine::of(roots, self.known().manifest.0.values()));
        passes.wine = Some((Instant::now(), paths, wine.clone()));
        Some(wine)
    }

    /// Runs `with` on a lookup of the disk as it is now, for `games`; `shared` lets it use the
    /// open passes' listing of the Wine prefixes.
    fn look<T>(
        &self,
        games: &[&Game],
        listings: Option<&Listings>,
        shared: bool,
        with: impl FnOnce(&Lookup<'_>) -> T,
    ) -> T {
        let roots = self.roots();
        let wine = shared
            .then(|| self.shared_wine(&roots))
            .flatten()
            .unwrap_or_else(|| Arc::new(Wine::of(&roots, games.iter().copied())));
        with(&Lookup {
            roots: &roots,
            app_dir: &self.app_dir,
            launchers: &self.launchers(),
            filter: &self.config.backup.filter,
            ignored: &self.config.backup.toggled_paths,
            steam_shortcuts: &self.steam_shortcuts.get(),
            wine: &wine,
            listings,
        })
    }
}

impl Ludusavi {
    /// Knows the games of `base` and the custom `games` from now on. The caller holds `base` for
    /// writing, so what was learned last is what counts.
    fn learn(&self, base: &Manifest, games: &[CustomGame]) {
        let mut manifest = base.clone();
        for game in games {
            manifest.add_custom_game(to_ludusavi(game));
        }
        let title_finder = TitleFinder::new(&self.config, &manifest, Default::default());
        let written = installs::shortcuts_written(&self.found_roots());
        self.steam_shortcuts.read(written, &title_finder);
        *self.known.write().unwrap() = Arc::new(Known {
            manifest,
            title_finder,
            custom: games.to_vec(),
        });
        self.refresh();
    }

    /// Goes on with another manifest; the custom games stay.
    pub fn use_manifest(&self, manifest: Manifest) {
        let mut base = self.base.write().unwrap();
        *base = manifest;
        let custom = self.known().custom.clone();
        self.learn(&base, &custom);
    }

    /// Waits while a game runs; whether it waited.
    fn wait_while_paused(&self) -> bool {
        let mut waited = false;
        while self.paused.load(Ordering::Relaxed) {
            std::thread::sleep(PAUSED_CHECK);
            waited = true;
        }
        waited
    }

    fn files_of(&self, game: &str, shared: bool) -> io::Result<Vec<PathBuf>> {
        let known = self.known();
        let Some(entry) = known.manifest.0.get(game) else {
            return Ok(vec![]);
        };
        let files = self.look(&[entry], None, shared, |lookup| lookup.files(game, entry))?;
        self.places.remember(game, &files, Instant::now());
        Ok(files)
    }
}
