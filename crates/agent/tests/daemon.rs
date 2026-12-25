//! The background service with short timings against a real server: the file watcher, pushes
//! from the server, settings, reports and reconnecting after the server was gone.

mod common;

use std::{sync::Arc, time::Duration};

use common::{GAME, Pc, pc, pc_with, server, server_contents};
use spielstand_agent::{
    client::Client,
    daemon::{Timings, run_with},
    engine::FakeScanner,
    settings::Sources,
    sync::Outcome,
};
use spielstand_protocol::SaveMode;
use tokio::{net::TcpListener, sync::Mutex, task::JoinHandle};

fn fast() -> Timings {
    Timings {
        catch_up: Duration::from_secs(3600),
        full_scan: Duration::from_secs(3600),
        process_poll: Duration::from_millis(200),
        quiet: Duration::from_millis(300),
        rewatch: Duration::from_millis(500),
        reconnect_min: Duration::from_millis(100),
        reconnect_max: Duration::from_millis(200),
        ..Timings::default()
    }
}

fn start(pc: &Pc) -> JoinHandle<()> {
    let agent = pc.agent.clone();
    tokio::spawn(async move {
        let _ = run_with(agent, fast()).await;
    })
}

/// Waits up to five seconds for `check` to hold.
async fn eventually<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..100 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test]
async fn a_changed_save_is_backed_up_without_a_session_end() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("first");
    let daemon = start(&desktop);
    eventually("the first state", || async {
        server_contents(&s, GAME).await.contains(&"first".into())
    })
    .await;
    // The watcher may only start after the first scan; give it a moment, then change the save.
    tokio::time::sleep(Duration::from_millis(700)).await;
    desktop.write_save("second, while playing");
    eventually("the changed state", || async {
        server_contents(&s, GAME)
            .await
            .contains(&"second, while playing".into())
    })
    .await;
    daemon.abort();
}

#[tokio::test]
async fn a_new_head_is_pushed_and_loaded_on_the_other_pc() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let daemon = start(&deck);
    eventually("the deck loads v1 on start", || async {
        deck.read_save().as_deref() == Some("v1")
    })
    .await;
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    eventually("the deck loads the pushed v2", || async {
        deck.read_save().as_deref() == Some("v2")
    })
    .await;
    daemon.abort();
}

/// A game added to Laufzeit is new to the scanner; each catch-up looks, not only the scan every 6 h.
#[cfg(unix)]
#[tokio::test]
async fn a_catch_up_follows_what_changed_in_laufzeit() {
    const SAVE: &str = "drive_c/users/steamuser/AppData/Roaming/Hades/1.sav";
    let s = server().await;
    let mut config = std::path::PathBuf::new();
    let desktop = pc_with(&s, "desktop", |home| {
        config = home.join("laufzeit.json");
        std::fs::write(&config, r#"{ "games": [] }"#).unwrap();
        let scanner = FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                ..Default::default()
            },
            profile_saves: [("Hades".to_string(), "AppData/Roaming/Hades".to_string())].into(),
            ..Default::default()
        };
        let sources = Sources {
            laufzeit_configs: vec![config.clone()],
            stellwerk_dir: None,
        };
        (scanner, sources)
    })
    .await;
    // Known from another PC, so the catch-up follows it once it is here.
    let prefix = desktop.home.join("Hades/prefix");
    let library = |prefix: &std::path::Path| {
        let games = serde_json::json!([
            { "name": "Hades", "prefix_path": prefix, "exe_path": prefix.join("drive_c/game.exe") }
        ]);
        std::fs::write(&config, serde_json::json!({ "games": games }).to_string()).unwrap();
    };
    let play = |prefix: &std::path::Path, state: &str| {
        common::make_prefix(prefix, &["steamuser"]);
        std::fs::create_dir_all(prefix.join(SAVE).parent().unwrap()).unwrap();
        std::fs::write(prefix.join(SAVE), state).unwrap();
    };
    play(&prefix, "run 1");
    library(&prefix);
    desktop.agent.after_session("Hades", 60).await.unwrap();
    let agent = desktop.agent.clone();
    let timings = Timings {
        catch_up: Duration::from_millis(500),
        ..fast()
    };
    let daemon = tokio::spawn(async move {
        let _ = run_with(agent, timings).await;
    });
    eventually("the daemon is there", || async {
        desktop.agent.status.subscribe().borrow().connected
    })
    .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let moved = desktop.home.join("sd/Hades/prefix");
    play(&moved, "run 2");
    library(&moved);
    eventually("the save in the new prefix is backed up", || async {
        server_contents(&s, "Hades").await.contains(&"run 2".into())
    })
    .await;
    daemon.abort();
}

/// The same rule as for the catch-up: only a game that is here, or was, has a place for it.
#[tokio::test]
async fn a_pushed_head_of_a_game_that_is_not_installed_is_not_loaded() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc_with(&s, "deck", |home| {
        let scanner = FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                ..Default::default()
            },
            games: [GAME, "Hades"]
                .map(|game| {
                    (
                        game.to_string(),
                        vec![home.join(".local/share/EldenRing").join(game)],
                    )
                })
                .into(),
            not_installed: vec![GAME.into()],
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    let daemon = start(&deck);
    eventually("the deck is online", || async {
        deck.agent.status.subscribe().borrow().connected
    })
    .await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(deck.read_slots().is_empty());
    assert_eq!(deck.agent.store.base(GAME).await.unwrap(), None);
    assert_eq!(deck.agent.problem(GAME), None);
    daemon.abort();
}

#[tokio::test]
async fn settings_from_the_web_ui_reach_the_running_agent_and_it_reports_back() {
    let s = server().await;
    let deck = pc(&s, "deck", false).await;
    deck.write_save("x");
    let daemon = start(&deck);
    eventually("the first report", || async {
        let (report,): (Option<String>,) = sqlx::query_as("SELECT report FROM devices")
            .fetch_one(&s.state.db)
            .await
            .unwrap();
        report.is_some_and(|r| r.contains(GAME))
    })
    .await;
    let res = s
        .admin(reqwest::Method::PUT, "/api/settings")
        .json(&serde_json::json!({ "defaultMode": "backup" }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    eventually("the pushed default mode", || async {
        deck.agent.configured_mode(GAME) == SaveMode::Backup
    })
    .await;
    eventually("a report in backup mode", || async {
        let (report,): (Option<String>,) = sqlx::query_as("SELECT report FROM devices")
            .fetch_one(&s.state.db)
            .await
            .unwrap();
        report.is_some_and(|r| r.contains("\"effectiveMode\":\"backup\""))
    })
    .await;
    daemon.abort();
}

/// A TCP forwarder that can be cut and opened again on the same port.
struct Proxy {
    port: u16,
    target: String,
    tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl Proxy {
    async fn open(port: u16, target: &str) -> Self {
        let proxy = Self {
            port,
            target: target.trim_start_matches("http://").to_string(),
            tasks: Arc::default(),
        };
        proxy.start().await;
        proxy
    }

    async fn start(&self) {
        let listener = TcpListener::bind(("127.0.0.1", self.port)).await.unwrap();
        let (target, tasks) = (self.target.clone(), self.tasks.clone());
        let accept = tokio::spawn(async move {
            while let Ok((mut inbound, _)) = listener.accept().await {
                let target = target.clone();
                let conn = tokio::spawn(async move {
                    if let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await {
                        let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                    }
                });
                tasks.lock().await.push(conn);
            }
        });
        self.tasks.lock().await.push(accept);
    }

    async fn cut(&self) {
        for t in self.tasks.lock().await.drain(..) {
            t.abort();
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn after_the_server_was_gone_the_agent_reconnects_and_catches_up() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let mut deck = pc(&s, "deck", false).await;
    let port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let proxy = Proxy::open(port, &s.url).await;
    deck.agent.client = Client::new(&format!("http://127.0.0.1:{port}"), &deck.agent.config.token);

    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let daemon = start(&deck);
    eventually("v1 on the deck", || async {
        deck.read_save().as_deref() == Some("v1")
    })
    .await;

    proxy.cut().await;
    desktop.write_save("v2 while the deck is cut off");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        deck.read_save().as_deref(),
        Some("v1"),
        "nothing can reach the deck"
    );

    proxy.start().await;
    eventually("the deck catches up after reconnecting", || async {
        deck.read_save().as_deref() == Some("v2 while the deck is cut off")
    })
    .await;
    daemon.abort();
}

/// Back up only: loading an older version from the web UI and playing on must not turn every
/// later session into a conflict ("played on two PCs" with one PC).
#[tokio::test]
async fn playing_on_after_loading_a_version_in_backup_mode_is_no_conflict() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    s.set_mode(GAME, Some("backup"), &[&desktop]).await;
    desktop.write_save("one");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let one = s.game(GAME).await["head"].as_str().unwrap().to_string();
    desktop.write_save("two");
    desktop.agent.after_session(GAME, 60).await.unwrap();

    let daemon = start(&desktop);
    let devices: serde_json::Value = s
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let device = devices[0]["id"].as_str().unwrap().to_string();
    let shown = s.game(GAME).await;
    let seen = serde_json::json!({ "head": shown["head"], "openBranches": shown["openBranches"] });
    let restore = || {
        s.admin(
            reqwest::Method::POST,
            &format!("/api/games/{}/restore", common::urlencode(GAME)),
        )
        .json(&serde_json::json!({ "device": device, "version": one, "seen": seen }))
        .send()
    };
    eventually("the web UI loads v1", || async {
        restore().await.unwrap().status().is_success()
    })
    .await;
    // Done once the desktop reported v1 as its state, the load's last step.
    eventually("the desktop holds v1", || async {
        desktop.read_save().as_deref() == Some("one")
            && s.game(GAME).await["versions"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["meta"]["id"] == one.as_str() && v["onDevices"][0] == "desktop")
    })
    .await;
    // Stopped, with all it started: a save watcher left running would record the sessions
    // below before `after_session` does (a flaky CI failure). Waiting past the quiet time shows it.
    daemon.abort();
    let _ = daemon.await;

    for session in ["three", "four"] {
        desktop.write_save(session);
        tokio::time::sleep(fast().quiet * 3).await;
        let outcome = desktop.agent.after_session(GAME, 60).await.unwrap();
        assert_eq!(outcome, Outcome::Uploaded, "{session}");
    }
    assert_eq!(s.game(GAME).await["conflict"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_is_online_before_it_has_looked_through_the_disk() {
    let s = server().await;
    let slow = pc_with(&s, "desktop", |home| {
        let mut games = std::collections::BTreeMap::new();
        games.insert(GAME.to_string(), vec![home.join(".local/share/EldenRing")]);
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games,
            scan_time: Duration::from_secs(5),
            ..Default::default()
        };
        (scanner, Default::default())
    })
    .await;
    let daemon = start(&slow);
    let started = std::time::Instant::now();
    while !s.state.hub.is_online(&slow.agent.config.device_id) {
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the agent waited for the scan before it connected"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    daemon.abort();
}

/// A PC whose disk counts how often it is looked through as a whole.
async fn counting(s: &common::Server) -> (Pc, Arc<std::sync::atomic::AtomicUsize>) {
    let scans = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = scans.clone();
    let pc = pc_with(s, "desktop", move |home| {
        let mut games = std::collections::BTreeMap::new();
        games.insert(GAME.to_string(), vec![home.join(".local/share/EldenRing")]);
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games,
            full_scans: counter,
            ..Default::default()
        };
        (scanner, Default::default())
    })
    .await;
    (pc, scans)
}

fn full_scans(scans: &std::sync::atomic::AtomicUsize) -> usize {
    scans.load(std::sync::atomic::Ordering::SeqCst)
}

#[tokio::test(flavor = "multi_thread")]
async fn connecting_with_the_same_settings_does_not_look_through_the_disk_again() {
    let s = server().await;
    let (desktop, scans) = counting(&s).await;
    let daemon = start(&desktop);
    eventually("online", || async {
        s.state.hub.is_online(&desktop.agent.config.device_id)
    })
    .await;
    eventually("the scan at the start", || async { full_scans(&scans) >= 1 }).await;
    // The settings the server sends on connecting are the ones the agent already has.
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(full_scans(&scans), 1);
    daemon.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_soon_after_a_full_scan_does_not_scan_again() {
    let s = server().await;
    let (desktop, scans) = counting(&s).await;
    std::fs::create_dir_all(&desktop.agent.dirs.data).unwrap();
    std::fs::write(desktop.agent.dirs.last_full_scan(), b"").unwrap();
    let daemon = start(&desktop);
    eventually("online", || async {
        s.state.hub.is_online(&desktop.agent.config.device_id)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(full_scans(&scans), 0);
    daemon.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_scan_every_6_hours_waits_while_a_game_runs() {
    let s = server().await;
    let (desktop, scans) = counting(&s).await;
    std::fs::create_dir_all(&desktop.agent.dirs.data).unwrap();
    std::fs::write(desktop.agent.dirs.last_full_scan(), b"").unwrap();
    let playing = spielstand_agent::running::lock(&desktop.agent.dirs, "Some Game").unwrap();
    let agent = desktop.agent.clone();
    // Not due at the start, due soon after. The start checks after asking the server for the
    // settings; with 300 ms a slow CI runner got there after the scan was due, and the scan at the
    // start does not wait for games (it was the CI failure on main).
    let timings = Timings {
        catch_up: Duration::from_millis(100),
        full_scan: Duration::from_secs(2),
        ..fast()
    };
    let daemon = tokio::spawn(async move {
        let _ = run_with(agent, timings).await;
    });
    tokio::time::sleep(Duration::from_millis(3000)).await;
    assert_eq!(full_scans(&scans), 0, "a game runs");
    drop(playing);
    eventually("the scan after the game", || async { full_scans(&scans) >= 1 }).await;
    daemon.abort();
}

/// A PC whose game keeps saves in two folders, the second made later; counts how often the
/// game's saves are looked for on the disk.
async fn two_folders(s: &common::Server) -> (Pc, Arc<std::sync::atomic::AtomicUsize>) {
    let looked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = looked.clone();
    let pc = pc_with(s, "desktop", move |home| {
        let mut games = std::collections::BTreeMap::new();
        games.insert(
            GAME.to_string(),
            vec![
                home.join(".local/share/EldenRing"),
                home.join(".local/share/EldenRing Later"),
            ],
        );
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games,
            looked: counter,
            ..Default::default()
        };
        (scanner, Default::default())
    })
    .await;
    (pc, looked)
}

#[tokio::test(flavor = "multi_thread")]
async fn rewatching_does_not_look_at_games_that_did_not_change() {
    let s = server().await;
    let (desktop, looked) = two_folders(&s).await;
    desktop.write_save("first");
    let daemon = start(&desktop);
    eventually("the first state", || async {
        server_contents(&s, GAME).await.contains(&"first".into())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let before = looked.load(std::sync::atomic::Ordering::SeqCst);
    // Five rewatches go by.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(looked.load(std::sync::atomic::Ordering::SeqCst), before);
    desktop.write_save("second");
    eventually("a change is still seen", || async {
        server_contents(&s, GAME).await.contains(&"second".into())
    })
    .await;
    daemon.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_in_a_folder_made_later_is_backed_up() {
    let s = server().await;
    let (desktop, _) = two_folders(&s).await;
    desktop.write_save("first");
    let daemon = start(&desktop);
    eventually("the first state", || async {
        server_contents(&s, GAME).await.contains(&"first".into())
    })
    .await;
    let later = desktop.home.join(".local/share/EldenRing Later");
    std::fs::create_dir_all(&later).unwrap();
    std::fs::write(later.join("slot.sav"), "in a new folder").unwrap();
    eventually("the save in the new folder", || async {
        server_contents(&s, GAME)
            .await
            .contains(&"in a new folder".into())
    })
    .await;
    daemon.abort();
}

/// The service watches a game's folder from the moment it knows the game, not from the next time
/// it works out all folders, 10 minutes later.
#[tokio::test(flavor = "multi_thread")]
async fn a_game_found_at_the_start_is_watched_right_away() {
    for _ in 0..5 {
        let s = server().await;
        let desktop = pc(&s, "desktop", false).await;
        desktop.write_save("first");
        let agent = desktop.agent.clone();
        let timings = Timings {
            rewatch: Duration::from_secs(3600),
            ..fast()
        };
        let daemon = tokio::spawn(async move {
            let _ = run_with(agent, timings).await;
        });
        eventually("the first state", || async {
            server_contents(&s, GAME).await.contains(&"first".into())
        })
        .await;
        tokio::time::sleep(Duration::from_millis(1000)).await;
        desktop.write_save("second");
        eventually("the changed state", || async {
            server_contents(&s, GAME).await.contains(&"second".into())
        })
        .await;
        daemon.abort();
    }
}
