//! Backup mode, other programs copying saves, and the overwrite alert.

mod common;

use common::{GAME, pc, pc_with, server, server_contents, syncthing_folder};
use spielstand_agent::{Mode, Outcome, client::Refused, engine::FakeScanner, lang::pick, settings::Sources};
use spielstand_core::portable::Anchors;
use spielstand_protocol::{CustomGame, SaveMode, refusals};

#[tokio::test]
async fn backup_mode_never_writes_a_save() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    s.set_mode(GAME, Some("backup"), &[&desktop, &deck]).await;

    desktop.write_save("desktop 1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.write_save("deck old");
    // Sync mode would ask which state to keep; backup mode only records the deck's, as a
    // second state next to the desktop's.
    assert!(matches!(
        deck.agent.prepare_launch(GAME).await,
        Outcome::Conflict { .. }
    ));
    assert!(deck.ui.asked.lock().unwrap().is_empty(), "nothing is asked");
    assert_eq!(deck.read_save().as_deref(), Some("deck old"));
    assert_eq!(
        deck.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::UpToDate
    );
    assert_eq!(deck.read_save().as_deref(), Some("deck old"));
    let contents = server_contents(&s, GAME).await;
    assert!(contents.contains(&"desktop 1".to_string()) && contents.contains(&"deck old".to_string()));
}

#[tokio::test]
async fn a_newer_state_copied_by_another_program_is_adopted_not_uploaded_again() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    s.set_mode(GAME, Some("backup"), &[&desktop, &deck]).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.write_save("v1"); // Stellwerk copied it
    deck.agent.observe(GAME).await.unwrap();
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.write_save("v2");
    let before = s.version_count(GAME).await;
    assert_eq!(deck.agent.observe(GAME).await.unwrap(), Outcome::UpToDate);
    assert_eq!(s.version_count(GAME).await, before, "nothing new to store");
    let game = s.game(GAME).await;
    let deck_row = game["locations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["deviceName"] == "deck")
        .unwrap();
    assert_eq!(
        deck_row["isCurrent"], true,
        "the server knows the deck holds the newest state"
    );
    assert!(game["alerts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn an_older_state_over_a_newer_one_raises_an_alert_and_can_be_put_back() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    s.set_mode(GAME, Some("backup"), &[&desktop, &deck]).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.write_save("v1");
    deck.agent.observe(GAME).await.unwrap();
    deck.write_save("v2 on the deck");
    deck.agent.after_session(GAME, 60).await.unwrap();

    // The other program brings the desktop's older v1 back over the deck's v2.
    deck.write_save("v1");
    assert_eq!(deck.agent.observe(GAME).await.unwrap(), Outcome::UpToDate);
    assert_eq!(
        deck.read_save().as_deref(),
        Some("v1"),
        "backup mode does not fight back"
    );
    let game = s.game(GAME).await;
    let alerts = game["alerts"].as_array().unwrap();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0]["deviceName"], "deck");
    assert!(
        deck.ui
            .notices
            .lock()
            .unwrap()
            .iter()
            .any(|n| n.contains(pick("älterer Spielstand", "older save")))
    );

    // One click in the web UI loads the lost state; the alert settles.
    let lost = alerts[0]["lostVersion"].as_str().unwrap().to_string();
    deck.agent.restore_version(GAME, &lost).await.unwrap();
    assert_eq!(deck.read_save().as_deref(), Some("v2 on the deck"));
    assert!(s.game(GAME).await["alerts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn sync_mode_puts_the_newest_state_back_after_an_overwrite() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.agent.prepare_launch(GAME).await;
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(deck.read_save().as_deref(), Some("v2"));

    deck.write_save("v1"); // copied over by hand from an old backup
    let outcome = deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(deck.read_save().as_deref(), Some("v2"));
    // Healed at once, so no alert stays open; the activity still tells what happened.
    assert!(s.game(GAME).await["alerts"].as_array().unwrap().is_empty());
    let activity: serde_json::Value = s
        .admin(reqwest::Method::GET, "/api/activity")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        activity
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["kind"] == "overwritten")
    );
}

#[tokio::test]
async fn saves_another_program_still_syncs_are_only_backed_up_until_excluded() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.write_save("deck own");
    let synced = deck.home.join(".local/share");
    syncthing_folder(&synced, "");

    let (mode, foreign) = deck.agent.effective_mode(GAME);
    assert_eq!(
        mode,
        SaveMode::Backup,
        "sync is configured, but Syncthing still writes there"
    );
    assert!(!foreign.unwrap().excluded);
    assert!(matches!(
        deck.agent.prepare_launch(GAME).await,
        Outcome::Conflict { .. }
    ));
    assert_eq!(deck.read_save().as_deref(), Some("deck own"), "nothing written");

    syncthing_folder(&synced, "/EldenRing/ER0000.sl2\n");
    let (mode, foreign) = deck.agent.effective_mode(GAME);
    assert_eq!(mode, SaveMode::Sync);
    assert!(foreign.unwrap().excluded);
}

#[tokio::test]
async fn the_device_report_says_where_saves_are_and_which_mode_applies() {
    let s = server().await;
    let deck = pc(&s, "deck", false).await;
    deck.write_save("x");
    syncthing_folder(&deck.home.join(".local/share"), "");
    deck.agent.observe(GAME).await.unwrap(); // the watcher saw the save
    let report = deck.agent.report().await.unwrap();
    let game = report.games.iter().find(|g| g.game == GAME).unwrap();
    assert_eq!(
        game.location.as_deref(),
        Some(deck.home.join(".local/share/EldenRing").to_str().unwrap())
    );
    assert_eq!(game.effective_mode, SaveMode::Backup);
    assert_eq!(game.foreign_sync.as_ref().unwrap().tool, "syncthing");

    let detail = s.game(GAME).await;
    // Without a version the game page does not exist yet; the device list shows the report.
    assert!(detail.get("locations").is_none() || detail["locations"].is_array());
    let devices: serde_json::Value = s
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(devices[0]["laufzeit"], false);
}

#[tokio::test]
async fn a_game_that_is_not_installed_here_gets_no_saves() {
    let s = server().await;
    let desktop = common::pc_with(&s, "desktop", |home| {
        let mut games = std::collections::BTreeMap::new();
        games.insert("Other Game".to_string(), vec![home.join(".local/share/Other")]);
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games,
            ..Default::default()
        };
        (scanner, spielstand_agent::settings::Sources::default())
    })
    .await;
    std::fs::create_dir_all(desktop.home.join(".local/share/Other")).unwrap();
    std::fs::write(desktop.home.join(".local/share/Other/s.dat"), "x").unwrap();
    desktop.agent.after_session("Other Game", 60).await.unwrap();
    let deck = pc(&s, "deck", false).await;
    let follow = deck.agent.games_to_follow().await;
    assert!(!follow.contains(&"Other Game".to_string()), "{follow:?}");
}

/// A PC proposes only a game nobody knows yet: the other PCs neither know nor follow it, so
/// nothing of it reaches their disks until the web UI takes it over. Until then it is only
/// backed up on the proposing PC.
#[tokio::test]
async fn a_proposed_custom_game_stays_on_its_pc_until_it_is_taken_over() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc_with(&s, "deck", |home| {
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    let settings = desktop.agent.client.propose(&proposal(false)).await.unwrap();
    desktop.agent.apply_settings(settings);
    assert_eq!(desktop.agent.effective_mode(GAME).0, SaveMode::Backup);
    assert!(desktop.agent.game_report(GAME, &Default::default()).proposed);

    desktop.write_save("desktop 1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    assert!(
        desktop.agent.client.propose(&proposal(false)).await.is_ok(),
        "its own proposal, changed"
    );
    deck.agent.refresh_settings().await;
    assert!(!deck.agent.games_to_follow().await.contains(&GAME.to_string()));
    assert_eq!(deck.read_save(), None, "nothing reached the deck");

    s.take_over(GAME).await;
    desktop.agent.refresh_settings().await;
    assert_eq!(desktop.agent.effective_mode(GAME).0, SaveMode::Sync);
}

/// A new-game proposal (`extend: false`) cannot take a name another PC already keeps versions of.
/// An `--extend` proposal (`extend: true`) is allowed, stays in backup-only mode on its PC, and
/// its uploads never move the head until the web UI takes it over.
#[tokio::test]
async fn a_known_game_proposal_requires_extend_and_never_moves_head_until_taken_over() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    deck.write_save("deck 1");
    deck.agent.after_session(GAME, 60).await.unwrap();
    let head_before = s.game(GAME).await["head"].clone();

    let refused = desktop.agent.client.propose(&proposal(false)).await.unwrap_err();
    let refused = refused.downcast_ref::<Refused>().unwrap();
    assert_eq!(
        (refused.status, refused.message.as_str()),
        (409, refusals::KNOWN_GAME)
    );

    let settings = desktop.agent.client.propose(&proposal(true)).await.unwrap();
    desktop.agent.apply_settings(settings);
    assert_eq!(desktop.agent.effective_mode(GAME).0, SaveMode::Backup);
    assert!(desktop.agent.game_report(GAME, &Default::default()).proposed);

    desktop.write_save("desktop extended");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    assert_eq!(
        s.game(GAME).await["head"],
        head_before,
        "an unapproved --extend proposal must not move the head"
    );
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(
        deck.read_save().as_deref(),
        Some("deck 1"),
        "nothing from the unapproved extension reaches other PCs"
    );

    s.take_over(GAME).await;
    desktop.agent.refresh_settings().await;
    deck.agent.refresh_settings().await;
    assert_eq!(desktop.agent.effective_mode(GAME).0, SaveMode::Sync);

    desktop
        .agent
        .restore_version(GAME, head_before.as_str().unwrap())
        .await
        .unwrap();
    desktop.write_save("desktop after take-over");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    assert_ne!(
        s.game(GAME).await["head"],
        head_before,
        "after take-over, uploads advance the head"
    );
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(
        deck.read_save().as_deref(),
        Some("desktop after take-over"),
        "after take-over, other PCs receive the new head"
    );
}

fn proposal(extend: bool) -> CustomGame {
    CustomGame {
        name: GAME.into(),
        files: vec!["<xdgData>/EldenRing".into()],
        extend,
        ..Default::default()
    }
}

#[tokio::test]
async fn a_report_goes_by_the_places_known_and_does_not_look_at_the_disk() {
    let s = server().await;
    let looked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = looked.clone();
    let deck = pc_with(&s, "deck", |home| {
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: [(GAME.to_string(), vec![home.join(".local/share/EldenRing")])].into(),
            looked: counter,
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    deck.write_save("v1");
    let looks = || looked.load(std::sync::atomic::Ordering::SeqCst);

    assert!(
        deck.agent
            .game_report(GAME, &Default::default())
            .location
            .is_some()
    );
    assert_eq!(looks(), 0);
    deck.agent.effective_mode(GAME);
    assert_eq!(looks(), 1, "what a sync decides by is looked for");
}

/// The desktop has v1 and v2; then something puts v1 back while the server is not reachable.
async fn an_older_save_comes_back_offline(s: &common::Server) -> (common::Pc, serde_json::Value) {
    let desktop = pc(s, "desktop", false).await;
    for v in ["v1", "v2"] {
        desktop.write_save(v);
        desktop.agent.after_session(GAME, 60).await.unwrap();
    }
    let v2 = s.game(GAME).await["head"].clone();
    desktop.write_save("v1");
    desktop.offline().sync_game(GAME, Mode::Background).await.unwrap();
    (desktop, v2)
}

#[tokio::test]
async fn an_older_save_put_back_offline_does_not_become_the_current_state() {
    let s = server().await;
    let (desktop, v2) = an_older_save_comes_back_offline(&s).await;
    desktop.agent.flush().await.unwrap();
    let game = s.game(GAME).await;
    assert_eq!(game["head"], v2);
    assert_eq!(game["alerts"][0]["lostVersion"], v2);

    let outcome = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
    assert!(s.game(GAME).await["alerts"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn playing_on_from_an_older_save_put_back_offline_asks_which_state_counts() {
    let s = server().await;
    let (desktop, v2) = an_older_save_comes_back_offline(&s).await;
    desktop.write_save("v1 played on");
    desktop.offline().after_session(GAME, 60).await.unwrap();
    desktop.agent.flush().await.unwrap();
    let game = s.game(GAME).await;
    assert_eq!(game["head"], v2);
    assert_eq!(game["conflict"], true);
    assert!(
        server_contents(&s, GAME)
            .await
            .contains(&"v1 played on".to_string())
    );
}

#[tokio::test]
async fn a_new_game_with_the_same_first_save_becomes_the_current_state() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    for v in ["start", "far", "start"] {
        desktop.write_save(v);
        desktop.agent.after_session(GAME, 60).await.unwrap();
    }
    let game = s.game(GAME).await;
    assert_eq!(game["versions"].as_array().unwrap().len(), 3);
    assert_eq!(game["head"], game["versions"][0]["meta"]["id"]);
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::UpToDate
    );
    assert_eq!(desktop.read_save().as_deref(), Some("start"));
}

/// The newer state another program replaced had not reached the server yet: the alert is raised
/// once it has, and the newer state comes back.
#[tokio::test]
async fn an_older_state_over_one_that_waits_for_its_upload_is_noticed_once_that_arrived() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    s.accept_uploads(&desktop, false);
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    desktop.write_save("v1");
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::WaitsForUpload
    );
    assert_eq!(desktop.read_save().as_deref(), Some("v1"));

    s.accept_uploads(&desktop, true);
    let outcome = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
    assert_eq!(desktop.ui.notices.lock().unwrap().len(), 1, "it said so");
}

/// A new PC has no save yet, and the folder it goes to is one Syncthing keeps in step.
#[tokio::test]
async fn the_first_load_into_a_folder_another_program_syncs_waits_until_it_is_left_out() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let deck = pc(&s, "deck", false).await;
    let synced = deck.home.join(".local/share");
    std::fs::create_dir_all(synced.join(".stfolder")).unwrap();

    let sync = async || deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(sync().await, Outcome::UpToDate);
    assert_eq!(deck.read_save(), None);
    let (mode, foreign) = deck.agent.reported_mode(GAME);
    assert_eq!(mode, SaveMode::Backup, "the web UI shows why");
    assert!(foreign.is_some_and(|f| !f.excluded));

    std::fs::write(synced.join(".stignore"), "/EldenRing\n").unwrap();
    assert!(matches!(sync().await, Outcome::Loaded(_)));
    assert_eq!(deck.read_save().as_deref(), Some("v1"));
    assert_eq!(deck.agent.reported_mode(GAME).0, SaveMode::Sync);
}
