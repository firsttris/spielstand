//! The launch wrapper and `sync` as the real binary: processes of their own next to the service.
//! For Linux only.

#![cfg(unix)]

mod common;

use std::{collections::BTreeMap, time::Duration};

use common::cli::Cli;
use spielstand_agent::{
    Mode,
    engine::FakeScanner,
    journal, locks, running,
    settings::Sources,
    store::{Base, Store},
};
use spielstand_core::portable::Anchors;

const HADES: &str = ".local/share/Hades/save";
const CELESTE: &str = ".local/share/Celeste/save";

/// Another PC with both games.
async fn deck(server: &common::Server) -> common::Pc {
    common::pc_with(server, "deck", |home| {
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: BTreeMap::from([
                ("Hades".to_string(), vec![home.join(".local/share/Hades")]),
                ("Celeste".to_string(), vec![home.join(".local/share/Celeste")]),
            ]),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await
}

async fn play(pc: &common::Pc, game: &str, save: &str, content: &str) {
    pc.agent.sync_game(game, Mode::Background).await.unwrap();
    let file = pc.home.join(save);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, content).unwrap();
    pc.agent.after_session(game, 60).await.unwrap();
}

async fn until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..400 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn sync_leaves_a_running_game_alone_and_goes_on_after_an_error() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let deck = deck(&server).await;
    cli.save(HADES, "hades 1");
    cli.save(CELESTE, "celeste 1");
    for game in ["Hades", "Celeste"] {
        assert!(cli.run(&["sync", game]).await.ok);
    }
    play(&deck, "Hades", HADES, "hades 2").await;
    play(&deck, "Celeste", CELESTE, "celeste 2").await;

    // A game this PC knows, whose state on the server it cannot load.
    play(&deck, "Hades", HADES, "hades 3").await;
    let store = Store::open(&cli.dirs().db()).await.unwrap();
    let hades = store.base("Hades").await.unwrap().unwrap();
    let game = running::lock(&cli.dirs(), "Celeste").unwrap();
    let ran = cli.run(&["sync"]).await;
    assert!(ran.ok, "{}", ran.stderr);
    assert!(ran.stdout.contains("Celeste: läuft gerade"), "{}", ran.stdout);
    assert_eq!(cli.read(CELESTE).as_deref(), Some("celeste 1"));
    assert_eq!(cli.read(HADES).as_deref(), Some("hades 3"));
    drop(game);

    // Celeste comes first and fails: its base is no version the server knows.
    std::fs::remove_file(cli.home.join(CELESTE)).unwrap();
    let unknown = Base {
        version: "unknown".into(),
        content_hash: "unknown".into(),
    };
    store.set_base("Celeste", &unknown).await.unwrap();
    play(&deck, "Hades", HADES, "hades 4").await;
    let ran = cli.run(&["sync"]).await;
    assert!(!ran.ok, "{}", ran.stdout);
    assert!(ran.stderr.contains("Celeste"), "{}", ran.stderr);
    assert_eq!(cli.read(HADES).as_deref(), Some("hades 4"));
    assert_ne!(store.base("Hades").await.unwrap().unwrap(), hades);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrapped_game_loads_before_counts_as_running_and_is_backed_up_after() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let deck = deck(&server).await;
    play(&deck, "Hades", HADES, "deck").await;
    let game = "cat \"$HOME/.local/share/Hades/save\" > \"$HOME/seen\"; until [ -e \"$HOME/quit\" ]; do sleep 0.05; done; \
                printf played > \"$HOME/.local/share/Hades/save\"; exit 7";
    let mut wrapper = cli
        .command(&["launch", "--game", "Hades", "--", "sh", "-c", game])
        .spawn()
        .unwrap();
    until("the game sees the deck's state", || {
        cli.read("seen").as_deref() == Some("deck")
    })
    .await;
    assert_eq!(running::wrapped(&cli.dirs()), ["Hades"]);
    play(&deck, "Hades", HADES, "deck again").await;
    let ran = cli.run(&["sync"]).await;
    assert!(ran.stdout.contains("Hades: läuft gerade"), "{}", ran.stdout);
    assert_eq!(cli.read(HADES).as_deref(), Some("deck"));

    cli.save("quit", "");
    let status = wrapper.wait().await.unwrap();
    assert_eq!(status.code(), Some(7), "the game's own exit code");
    assert!(running::wrapped(&cli.dirs()).is_empty());
    assert!(
        common::server_contents(&server, "Hades")
            .await
            .contains(&"played".to_string())
    );
}

/// The wrapper is killed (the battery dies, a crash): nothing it held stays held.
#[tokio::test(flavor = "multi_thread")]
async fn a_killed_wrapper_leaves_no_running_game_behind() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    cli.save(HADES, "x");
    let mut wrapper = cli
        .command(&["launch", "--game", "Hades", "--", "sleep", "3"])
        .spawn()
        .unwrap();
    until("the game runs", || !running::wrapped(&cli.dirs()).is_empty()).await;
    wrapper.kill().await.unwrap();
    assert!(running::wrapped(&cli.dirs()).is_empty());
    let ran = cli.run(&["sync", "Hades"]).await;
    assert!(ran.ok && !ran.stdout.contains("läuft gerade"), "{}", ran.stdout);
}

fn terminate(process: &tokio::process::Child) {
    let pid = process.id().unwrap() as i32;
    // SAFETY: a signal to a child this test started and has not waited for.
    unsafe { libc::kill(pid, libc::SIGTERM) };
}

/// systemd stops the service, or the person the command, while a save is being written.
#[tokio::test(flavor = "multi_thread")]
async fn a_process_told_to_stop_ends_its_write_first() {
    use std::os::unix::process::ExitStatusExt;

    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let deck = deck(&server).await;
    cli.save(HADES, "one");
    assert!(cli.run(&["sync", "Hades"]).await.ok);
    play(&deck, "Hades", HADES, "two").await;
    let dirs = cli.dirs();
    let turn = locks::write_turn(&dirs, "Hades", locks::WRITE_WAIT).unwrap();
    let mut sync = cli.command(&["sync", "Hades"]).spawn().unwrap();
    until("the write is about to begin", || {
        !journal::games(&dirs).is_empty()
    })
    .await;
    terminate(&sync);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(sync.try_wait().unwrap().is_none(), "it still writes");
    drop(turn);
    let status = sync.wait().await.unwrap();
    assert_eq!(status.signal(), Some(libc::SIGTERM));
    assert_eq!(cli.read(HADES).as_deref(), Some("two"));
    let store = Store::open(&dirs.db()).await.unwrap();
    let head = server.game("Hades").await["head"].as_str().unwrap().to_string();
    assert_eq!(store.base("Hades").await.unwrap().unwrap().version, head);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrapper_told_to_stop_during_the_game_ends_at_once() {
    use std::os::unix::process::ExitStatusExt;

    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let mut wrapper = cli
        .command(&[
            "launch",
            "--game",
            "Hades",
            "--",
            "sh",
            "-c",
            "echo > \"$HOME/up\"; sleep 3",
        ])
        .spawn()
        .unwrap();
    until("the game runs", || cli.read("up").is_some()).await;
    terminate(&wrapper);
    let ended = tokio::time::timeout(Duration::from_secs(2), wrapper.wait()).await;
    assert_eq!(ended.unwrap().unwrap().signal(), Some(libc::SIGTERM));
}

/// Looking through the whole disk waits while a game runs, for hours; the service does not wait
/// with it when it is told to stop.
#[tokio::test(flavor = "multi_thread")]
async fn a_service_whose_scan_waits_for_a_game_stops_at_once() {
    use std::os::unix::process::ExitStatusExt;

    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let games: String = (0..500)
        .map(|n| format!("G{n}:\n  files:\n    <home>/g{n}:\n      tags: [save]\n"))
        .collect();
    std::fs::write(cli.root.join("manifest.yaml"), games).unwrap();
    let dirs = cli.dirs();
    let game = running::lock(&dirs, "Hades").unwrap();
    let mut service = cli.command(&["run"]).spawn().unwrap();
    until("the service has begun", || dirs.last_tidied().exists()).await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(!dirs.last_full_scan().exists(), "the scan waits");
    terminate(&service);
    let ended = tokio::time::timeout(Duration::from_secs(2), service.wait()).await;
    assert_eq!(ended.unwrap().unwrap().signal(), Some(libc::SIGTERM));
    drop(game);
}
