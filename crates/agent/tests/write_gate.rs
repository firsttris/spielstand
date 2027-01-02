//! What every write to a save has to pass, also between the processes of one PC: the service, the
//! launch wrapper and the command line each have an agent of their own on the same files.

mod common;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use common::{GAME, Pc, Server, pc, pc_with, pc_with_scanner, server, server_contents};
use spielstand_agent::{
    Mode, Outcome,
    engine::{FakeScanner, Scanner},
    gate::{Refusal, refusal},
    locks, running,
    settings::Sources,
};
use spielstand_core::portable::Anchors;

fn disk(home: &Path) -> FakeScanner {
    FakeScanner {
        anchors: Anchors {
            home: home.to_path_buf(),
            roots: vec![],
            windows: None,
        },
        games: BTreeMap::from([(GAME.to_string(), vec![home.join(".local/share/EldenRing")])]),
        ..Default::default()
    }
}

/// `behind` has v1, the server v2 from another PC.
async fn a_newer_head(s: &Server, behind: &Pc) -> String {
    let other = pc(s, "other", false).await;
    other.write_save("v1");
    other.agent.after_session(GAME, 60).await.unwrap();
    behind.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(behind.read_save().as_deref(), Some("v1"));
    other.write_save("v2");
    other.agent.after_session(GAME, 60).await.unwrap();
    s.game(GAME).await["head"].as_str().unwrap().to_string()
}

/// Files the agent left next to the save.
fn left_over(pc: &Pc) -> bool {
    std::fs::read_dir(pc.save_file().parent().unwrap())
        .unwrap()
        .any(|e| spielstand_agent::disk::is_staging(&e.unwrap().path()))
}

#[tokio::test]
async fn a_session_whose_upload_fails_is_not_undone() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();

    s.accept_uploads(&desktop, false);
    desktop.write_save("v2");
    assert_eq!(
        desktop.agent.after_session(GAME, 60).await.unwrap(),
        Outcome::Offline
    );
    for mode in [Mode::Background, Mode::Launch] {
        assert_eq!(
            desktop.agent.sync_game(GAME, mode).await.unwrap(),
            Outcome::WaitsForUpload
        );
        assert_eq!(desktop.read_save().as_deref(), Some("v2"));
    }
    desktop.write_save("v3");
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::WaitsForUpload
    );

    s.accept_uploads(&desktop, true);
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::UpToDate
    );
    assert_eq!(desktop.read_save().as_deref(), Some("v3"));
    let detail = s.game(GAME).await;
    assert_eq!(detail["conflict"], false, "one line of versions");
    assert_eq!(server_contents(&s, GAME).await.len(), 3);
}

/// Another game's version blocks the outbox: this game's is behind it.
#[tokio::test]
async fn a_session_behind_another_games_failing_upload_is_not_undone() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let head = s.game(GAME).await["head"].as_str().unwrap().to_string();
    let mut other = desktop.agent.client.meta(&head).await.unwrap();
    other.id = "00000000".into();
    other.game = "Other".into();
    let gone = desktop.home.join("no-such-package");
    desktop.agent.store.enqueue(&other, &gone).await.unwrap();
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
}

/// The service fetched the heads for its catch-up; meanwhile the launch wrapper uploaded.
#[tokio::test]
async fn the_wrappers_upload_is_not_undone_by_a_pass_of_the_service() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let wrapper = desktop.other_process().await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let pass = desktop.agent.pass();
    let sync = || desktop.agent.sync_in(GAME, Mode::Background, Some(&pass));
    sync().await.unwrap();

    desktop.write_save("v2");
    wrapper.after_session(GAME, 60).await.unwrap();
    assert_eq!(sync().await.unwrap(), Outcome::UpToDate);
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));

    // Played on since: that is no conflict with the head the pass remembers.
    pass_again(&desktop, &wrapper).await;
}

async fn pass_again(desktop: &Pc, wrapper: &spielstand_agent::Agent) {
    let pass = desktop.agent.pass();
    let sync = || desktop.agent.sync_in(GAME, Mode::Background, Some(&pass));
    sync().await.unwrap();
    desktop.write_save("v3");
    wrapper.after_session(GAME, 60).await.unwrap();
    desktop.write_save("v4");
    assert_eq!(sync().await.unwrap(), Outcome::Uploaded);
    assert!(desktop.ui.notices.lock().unwrap().is_empty());
}

#[tokio::test]
async fn nothing_is_loaded_while_the_wrapper_runs_the_game() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let v2 = a_newer_head(&s, &desktop).await;
    let game = running::lock(&desktop.agent.dirs, GAME).unwrap();
    for mode in [Mode::Background, Mode::Manual] {
        assert_eq!(
            desktop.agent.sync_game(GAME, mode).await.unwrap(),
            Outcome::GameRuns
        );
    }
    let refused = desktop.agent.restore_version(GAME, &v2).await.unwrap_err();
    assert_eq!(refusal(&refused), Some(Refusal::GameRuns));
    assert_eq!(desktop.read_save().as_deref(), Some("v1"));
    assert_eq!(desktop.agent.problem(GAME), None, "nothing is wrong");
    drop(game);
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::Loaded(v2)
    );
}

/// A program that runs for half a minute when given these arguments. A copy keeps its name: uutils
/// (Ubuntu 26.04) is one binary that picks its tool by name.
fn long_running() -> (PathBuf, &'static [&'static str]) {
    match std::env::var("SystemRoot") {
        Ok(windows) => (
            Path::new(&windows).join("System32/ping.exe"),
            &["-n", "30", "127.0.0.1"],
        ),
        Err(_) => ("/bin/sleep".into(), &["30"]),
    }
}

fn program_name() -> std::ffi::OsString {
    long_running().0.file_name().unwrap().to_owned()
}

fn copy_into(install: &Path) -> PathBuf {
    let program = install.join(program_name());
    std::fs::copy(long_running().0, &program).unwrap();
    program
}

/// A PC with the game installed, a program in its folder.
async fn installed(s: &Server) -> (Pc, PathBuf) {
    let desktop = pc_with(s, "desktop", |home| {
        let install = home.join("Games/Elden Ring");
        std::fs::create_dir_all(&install).unwrap();
        copy_into(&install);
        let mut scanner = disk(home);
        scanner.install_dirs = vec![(GAME.to_string(), install)];
        (scanner, Sources::default())
    })
    .await;
    let program = desktop.home.join("Games/Elden Ring").join(program_name());
    (desktop, program)
}

fn spawn(command: &mut std::process::Command) -> std::process::Child {
    // A file just written can be briefly "busy" for exec while another test forks (ETXTBSY).
    (0..40)
        .find_map(|_| {
            let spawned = command.spawn();
            if spawned.as_ref().is_err_and(|e| e.raw_os_error() == Some(26)) {
                std::thread::sleep(Duration::from_millis(50));
                return None;
            }
            Some(spawned.unwrap())
        })
        .expect("the copied binary stayed busy")
}

/// A game started without the wrapper, after the service last looked at the processes; then it
/// is started again through the wrapper.
#[tokio::test]
async fn nothing_is_loaded_while_a_process_of_the_game_runs() {
    let s = server().await;
    let (desktop, sleep) = installed(&s).await;
    let v2 = a_newer_head(&s, &desktop).await;
    let mut game = spawn(std::process::Command::new(&sleep).args(long_running().1));
    assert!(desktop.agent.is_running(GAME));
    for mode in [Mode::Background, Mode::Launch] {
        assert_eq!(
            desktop.agent.sync_game(GAME, mode).await.unwrap(),
            Outcome::GameRuns,
            "{mode:?}"
        );
        assert_eq!(desktop.read_save().as_deref(), Some("v1"));
    }
    game.kill().unwrap();
    game.wait().unwrap();
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Launch).await.unwrap(),
        Outcome::Loaded(v2)
    );
}

/// The service reads the install folders every ten minutes; the game was installed and started,
/// without the wrapper, right after that.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_loaded_into_a_game_installed_a_moment_ago() {
    let s = server().await;
    let (desktop, scanner) = hooked_pc(&s).await;
    a_newer_head(&s, &desktop).await;
    assert!(!desktop.agent.is_running(GAME));
    let install = desktop.home.join("Games/Elden Ring");
    std::fs::create_dir_all(&install).unwrap();
    let program = copy_into(&install);
    scanner
        .installed
        .lock()
        .unwrap()
        .push((GAME.to_string(), install));
    let mut game = spawn(std::process::Command::new(&program).args(long_running().1));
    let synced = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    game.kill().unwrap();
    game.wait().unwrap();
    assert_eq!(synced, Outcome::GameRuns);
    assert_eq!(desktop.read_save().as_deref(), Some("v1"));
}

/// The mixture an interrupted load left is put right before a start, but not under a game that
/// was started without the wrapper.
#[tokio::test]
async fn an_interrupted_load_is_not_settled_while_a_process_of_the_game_runs() {
    let s = server().await;
    let (desktop, sleep) = installed(&s).await;
    let deck = pc(&s, "deck", false).await;
    for state in ["old", "new"] {
        for slot in [0, 1] {
            deck.write_slot(slot, state);
        }
        deck.agent.after_session(GAME, 60).await.unwrap();
        if state == "new" {
            desktop.cut_power_at(common::WRITTEN);
        }
        let synced = desktop.agent.sync_game(GAME, Mode::Background).await;
        assert_eq!(synced.is_err(), state == "new");
    }
    desktop.power_is_back();
    desktop.write_slot(1, "old");
    let mixture = desktop.read_slots();
    let mut game = spawn(std::process::Command::new(&sleep).args(long_running().1));
    let while_it_runs = desktop.agent.prepare_launch(GAME).await;
    let left = desktop.read_slots();
    game.kill().unwrap();
    game.wait().unwrap();
    assert_eq!(while_it_runs, Outcome::GameRuns);
    assert_eq!(left, mixture);
    assert!(matches!(
        desktop.agent.prepare_launch(GAME).await,
        Outcome::Loaded(_)
    ));
}

/// What starts the wrapper names the game's folder too, and is not always its ancestor
/// (`flatpak-spawn --host`).
#[cfg(unix)]
#[tokio::test]
async fn what_started_the_wrapper_is_not_the_game() {
    let s = server().await;
    let (desktop, sleep) = installed(&s).await;
    let v2 = a_newer_head(&s, &desktop).await;
    let call = format!("sleep 30; : spielstand-agent launch '{}'", sleep.display());
    let mut starter = spawn(std::process::Command::new("sh").args(["-c", &call]));
    let loaded = desktop.agent.sync_game(GAME, Mode::Launch).await.unwrap();
    starter.kill().unwrap();
    starter.wait().unwrap();
    assert_eq!(loaded, Outcome::Loaded(v2));
}

type Hook = Box<dyn FnMut(usize) + Send>;

/// The fake disk, with something that happens at each look at the save files.
struct Hooked {
    inner: FakeScanner,
    looks: AtomicUsize,
    hook: Mutex<Option<Hook>>,
    /// A save the listing that a pass shares does not show yet.
    not_listed: Mutex<Option<PathBuf>>,
    /// Games installed since the test began, besides those of `inner`.
    installed: Mutex<Vec<(String, PathBuf)>>,
}

impl Hooked {
    fn arm(&self, hook: impl FnMut(usize) + Send + 'static) {
        self.looks.store(0, Ordering::SeqCst);
        *self.hook.lock().unwrap() = Some(Box::new(hook));
    }
}

impl Scanner for Hooked {
    fn anchors(&self) -> Anchors {
        self.inner.anchors()
    }
    fn save_files(&self, game: &str) -> std::io::Result<Vec<PathBuf>> {
        let look = self.looks.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(hook) = self.hook.lock().unwrap().as_mut() {
            hook(look);
        }
        self.inner.save_files(game)
    }
    fn is_config(&self, game: &str, portable: &str) -> bool {
        self.inner.is_config(game, portable)
    }
    fn save_files_for_deciding(&self, game: &str) -> std::io::Result<Vec<PathBuf>> {
        let hidden = self.not_listed.lock().unwrap().clone();
        let mut files = self.save_files(game)?;
        files.retain(|f| Some(f) != hidden.as_ref());
        Ok(files)
    }
    fn begin_pass(&self) {}
    fn end_pass(&self) {}
    fn pause(&self, _: bool) {}
    fn games_with_saves(&self) -> Vec<String> {
        self.inner.games_with_saves()
    }
    fn steam_cloud(&self, game: &str) -> bool {
        self.inner.steam_cloud(game)
    }
    fn game_for_steam_app(&self, app_id: u32) -> Option<String> {
        self.inner.game_for_steam_app(app_id)
    }
    fn install_dirs(&self) -> Vec<(String, PathBuf)> {
        let mut dirs = self.inner.install_dirs();
        dirs.extend(self.installed.lock().unwrap().clone());
        dirs
    }
    fn shortcut_dirs(&self) -> Vec<(String, PathBuf)> {
        self.inner.shortcut_dirs()
    }
    fn installed_games(&self) -> BTreeSet<String> {
        self.inner.installed_games()
    }
    fn configure(&self, prefixes: Vec<PathBuf>, folders: Vec<PathBuf>, own: BTreeMap<String, PathBuf>) {
        self.inner.configure(prefixes, folders, own)
    }
    fn own_prefix(&self, game: &str) -> Option<PathBuf> {
        self.inner.own_prefix(game)
    }
    fn find_title(&self, name: &str) -> Option<String> {
        self.inner.find_title(name)
    }
    fn in_manifest(&self, game: &str) -> bool {
        self.inner.in_manifest(game)
    }
}

async fn hooked_pc(s: &Server) -> (Pc, Arc<Hooked>) {
    let slot: Arc<Mutex<Option<Arc<Hooked>>>> = Arc::default();
    let made = slot.clone();
    let pc = pc_with_scanner(s, "desktop", move |home| {
        let scanner = Arc::new(Hooked {
            inner: disk(home),
            looks: AtomicUsize::new(0),
            hook: Mutex::default(),
            not_listed: Mutex::default(),
            installed: Mutex::default(),
        });
        *made.lock().unwrap() = Some(scanner.clone());
        (scanner as Arc<dyn Scanner>, Sources::default())
    })
    .await;
    let scanner = slot.lock().unwrap().clone().unwrap();
    (pc, scanner)
}

/// While a load backs up what is there, after it found the game closed, the game starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_game_that_starts_during_a_load_keeps_its_saves() {
    let s = server().await;
    let (desktop, scanner) = hooked_pc(&s).await;
    a_newer_head(&s, &desktop).await;
    let game = Arc::new(Mutex::new(None));
    let (started, dirs) = (game.clone(), desktop.agent.dirs.clone());
    scanner.arm(move |look| {
        if look == 2 {
            *started.lock().unwrap() = Some(running::lock(&dirs, GAME).unwrap());
        }
    });
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::GameRuns
    );
    assert!(game.lock().unwrap().is_some(), "it did start");
    assert_eq!(desktop.read_save().as_deref(), Some("v1"));
    assert!(!left_over(&desktop));
}

/// The save changes after a load backed up what was there: at whichever look of the flow it
/// happens, the new state becomes a version and stays on the disk, as a conflict.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_that_changes_during_a_load_is_not_written_over() {
    for at in 1..=4 {
        let s = server().await;
        let (desktop, scanner) = hooked_pc(&s).await;
        a_newer_head(&s, &desktop).await;
        let save = desktop.save_file();
        scanner.arm(move |look| {
            if look == at {
                std::fs::write(&save, "played since").unwrap();
            }
        });
        let outcome = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
        assert!(
            matches!(outcome, Outcome::Conflict { .. }),
            "look {at}: {outcome:?}"
        );
        assert_eq!(desktop.read_save().as_deref(), Some("played since"), "look {at}");
        assert!(
            server_contents(&s, GAME)
                .await
                .contains(&"played since".to_string()),
            "look {at}"
        );
        assert!(!left_over(&desktop));
    }
}

/// A pass decides by a listing from before a save appeared: backing up finds it, and what follows
/// is decided with it.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_a_pass_did_not_list_yet_is_not_written_over() {
    let s = server().await;
    let (desktop, scanner) = hooked_pc(&s).await;
    a_newer_head(&s, &desktop).await;
    let versions = s.version_count(GAME).await;
    desktop.write_slot(1, "a new slot");
    *scanner.not_listed.lock().unwrap() = Some(desktop.slot_file(1));
    let pass = desktop.agent.pass();
    let outcome = desktop
        .agent
        .sync_in(GAME, Mode::Background, Some(&pass))
        .await
        .unwrap();
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    assert_eq!(
        std::fs::read_to_string(desktop.slot_file(1)).unwrap(),
        "a new slot"
    );
    assert_eq!(s.version_count(GAME).await, versions + 1);
}

/// Loading a version by hand goes through in that case, over the new state once it is a version.
#[tokio::test(flavor = "multi_thread")]
async fn a_load_by_hand_keeps_a_save_that_changes_during_it() {
    let s = server().await;
    let (desktop, scanner) = hooked_pc(&s).await;
    let v2 = a_newer_head(&s, &desktop).await;
    let save = desktop.save_file();
    scanner.arm(move |look| {
        if look == 3 {
            std::fs::write(&save, "played since").unwrap();
        }
    });
    desktop.agent.restore_version(GAME, &v2).await.unwrap();
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
    assert!(
        server_contents(&s, GAME)
            .await
            .contains(&"played since".to_string())
    );
}

/// Another process hangs while it works on the game: the game starts anyway, after a bounded
/// wait and with the state on the disk.
#[tokio::test]
async fn a_game_starts_although_another_process_never_lets_go() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let v2 = a_newer_head(&s, &desktop).await;
    let mut wrapper = desktop.other_process().await;
    wrapper.launch_wait = Duration::from_millis(300);
    let hanging = locks::work(&desktop.agent.dirs, GAME, Duration::ZERO)
        .await
        .unwrap();
    let started = Instant::now();
    let _running = running::lock(&wrapper.dirs, GAME).unwrap();
    assert_eq!(wrapper.prepare_launch(GAME).await, Outcome::Offline);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(desktop.read_save().as_deref(), Some("v1"));
    assert_eq!(desktop.ui.notices.lock().unwrap().len(), 1, "it says so");
    drop(hanging);
    assert_eq!(
        wrapper.prepare_launch(GAME).await,
        Outcome::Loaded(v2),
        "its own mark does not stop the wrapper"
    );
}

/// The service and the wrapper sync the same game at once: they take turns.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_processes_that_sync_one_game_at_once_take_turns() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let v2 = a_newer_head(&s, &desktop).await;
    let wrapper = desktop.other_process().await;
    let service = desktop.agent.clone();
    let (a, b) = tokio::join!(
        tokio::spawn(async move { service.sync_game(GAME, Mode::Background).await.unwrap() }),
        tokio::spawn(async move { wrapper.sync_game(GAME, Mode::Background).await.unwrap() }),
    );
    let mut outcomes = [a.unwrap(), b.unwrap()];
    outcomes.sort_by_key(|o| *o == Outcome::UpToDate);
    assert_eq!(outcomes, [Outcome::Loaded(v2), Outcome::UpToDate]);
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
}

/// The wrapper is killed right after an upload: its package is in the cache already, but still
/// in the outbox's list. That must not hold up every upload, and with them every load, for good.
#[tokio::test]
async fn an_upload_cut_short_after_it_arrived_does_not_block_the_outbox() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.offline().after_session(GAME, 60).await.unwrap();
    let sent = desktop.agent.store.pending().await.unwrap().remove(0);
    desktop.agent.client.upload(&sent.meta, &sent.blob).await.unwrap();
    let cache = desktop.agent.dirs.cache();
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::rename(&sent.blob, cache.join(sent.blob.file_name().unwrap())).unwrap();

    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    assert_eq!(desktop.agent.store.pending_count().await.unwrap(), 0);
    assert_eq!(server_contents(&s, GAME).await.len(), 2);
}

/// The server goes silent in the middle of a game's start (it answered the heads just before).
#[tokio::test]
async fn a_game_starts_although_the_server_goes_silent_after_a_load() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let v2 = a_newer_head(&s, &desktop).await;
    let silent = silent_at(&s, spielstand_protocol::paths::BASES).await;
    let mut wrapper = desktop.other_process().await;
    wrapper.client = spielstand_agent::client::Client::new(&silent, wrapper.client.token());
    let start = tokio::time::timeout(Duration::from_secs(30), wrapper.prepare_launch(GAME));
    assert_eq!(start.await.expect("the start hangs"), Outcome::Loaded(v2));
}

/// The server under another address, where requests to `path` are never answered.
async fn silent_at(s: &Server, path: &'static str) -> String {
    let silence = move |request: axum::extract::Request, next: axum::middleware::Next| async move {
        if request.uri().path() == path {
            std::future::pending::<()>().await;
        }
        next.run(request).await
    };
    let app = spielstand_server::router(s.state.clone()).layer(axum::middleware::from_fn(silence));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    url
}
