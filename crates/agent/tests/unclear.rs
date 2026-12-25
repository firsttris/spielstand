//! A place that is not there, cannot be read or could be several is said, not guessed: nothing is
//! uploaded or written for the game until it is clear, and what turns up in another place is a
//! state of its own, never the next one of the state known before.
//! For Linux only.

#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};

use common::{GAME, Pc, Server, pc, pc_with, server, server_contents};
use spielstand_agent::{Mode, Outcome, engine::FakeScanner, settings::Sources};
use spielstand_core::portable::Anchors;

const HADES: &str = "Hades";
const SAVES: &str = "AppData/Roaming/Hades";

/// What the agent says is wrong with `game`, and what the server got to know of it.
async fn said(pc: &Pc, game: &str) -> String {
    let report = pc.agent.report().await.unwrap();
    let found = report.games.iter().find(|g| g.game == game);
    let problem = found.and_then(|g| g.problem.clone());
    serde_json::to_value(problem).unwrap()["kind"]
        .as_str()
        .unwrap_or("nothing")
        .to_string()
}

fn prefix(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir.join("drive_c/users/steamuser")).unwrap();
    std::fs::write(dir.join("system.reg"), "WINE REGISTRY").unwrap();
    dir.join("drive_c/users/steamuser").join(SAVES).join("save.sav")
}

fn write(file: &Path, content: &str) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, content).unwrap();
}

fn read(file: &Path) -> Option<String> {
    std::fs::read_to_string(file).ok()
}

/// A PC whose Laufzeit has the game's prefix on another drive, with an old one at home.
async fn with_an_old_prefix(s: &Server) -> (Pc, PathBuf, PathBuf) {
    let (mut own, mut old) = (PathBuf::new(), PathBuf::new());
    let pc = pc_with(s, "desktop", |home| {
        (own, old) = (home.join("sd/Hades/prefix"), home.join("Games/Old/prefix"));
        prefix(&own);
        prefix(&old);
        let config = home.join("laufzeit.json");
        let games = serde_json::json!({ "games": [
            { "name": HADES, "prefix_path": own, "exe_path": own.join("drive_c/game.exe") },
            { "name": "Hades (old)", "prefix_path": old, "exe_path": old.join("drive_c/game.exe") },
        ]});
        std::fs::write(&config, games.to_string()).unwrap();
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            profile_saves: [(HADES.into(), SAVES.into())].into(),
            ..Default::default()
        };
        let sources = Sources {
            laufzeit_configs: vec![config],
            stellwerk_dir: None,
        };
        (scanner, sources)
    })
    .await;
    (pc, own, old)
}

#[tokio::test]
async fn while_the_games_own_prefix_is_away_another_one_does_not_stand_in_for_it() {
    let s = server().await;
    let (pc, own, old) = with_an_old_prefix(&s).await;
    let (current, stale) = (prefix(&own), prefix(&old));
    write(&current, "current run");
    write(&stale, "months ago");
    pc.agent.after_session(HADES, 60).await.unwrap();
    let head = s.game(HADES).await["head"].clone();

    let away = own.with_file_name("not mounted");
    std::fs::rename(&own, &away).unwrap();
    pc.agent.configure_scanner();
    assert!(pc.agent.sync_game(HADES, Mode::Background).await.is_err());
    assert!(pc.agent.after_session(HADES, 60).await.is_err());
    assert_eq!(s.version_count(HADES).await, 1, "the old save is no new state");
    let head_id = head.as_str().unwrap();
    assert!(pc.agent.restore_version(HADES, head_id).await.is_err());
    assert_eq!(
        read(&stale).as_deref(),
        Some("months ago"),
        "nor is it written over"
    );
    assert_eq!(said(&pc, HADES).await, "placeMissing");

    std::fs::rename(&away, &own).unwrap();
    pc.agent.configure_scanner();
    let outcome = pc.agent.sync_game(HADES, Mode::Background).await.unwrap();
    assert_eq!(outcome, Outcome::UpToDate);
    assert_eq!(said(&pc, HADES).await, "nothing");
    assert_eq!(s.game(HADES).await["head"], head);
}

/// Without an assignment nothing says which prefix is the game's: a save in another one, once the
/// one known is gone, does not become everybody's state by itself.
#[tokio::test]
async fn a_save_in_another_place_does_not_follow_on_the_one_known() {
    let s = server().await;
    let (mut first, mut second) = (PathBuf::new(), PathBuf::new());
    let pc = pc_with(&s, "desktop", |home| {
        (first, second) = (home.join("Games/a/prefix"), home.join("Games/b/prefix"));
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            profile_saves: [(HADES.into(), SAVES.into())].into(),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    pc.agent.apply_settings(spielstand_protocol::AgentSettings {
        game_folders: vec!["~/Games".into()],
        ..Default::default()
    });
    let known = prefix(&first);
    write(&known, "current run");
    pc.agent.configure_scanner();
    pc.agent.after_session(HADES, 60).await.unwrap();
    let head = s.game(HADES).await["head"].clone();

    // Moved with its save: the same state.
    std::fs::rename(&first, first.with_file_name("moved")).unwrap();
    pc.agent.configure_scanner();
    let outcome = pc.agent.sync_game(HADES, Mode::Background).await.unwrap();
    assert_eq!(outcome, Outcome::UpToDate);

    // Gone, and another one with another save is there.
    std::fs::remove_dir_all(first.with_file_name("moved")).unwrap();
    let other = prefix(&second);
    write(&other, "another run");
    pc.agent.configure_scanner();
    let outcome = pc.agent.sync_game(HADES, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    let detail = s.game(HADES).await;
    assert_eq!(detail["head"], head);
    assert_eq!(detail["openBranches"].as_array().unwrap().len(), 1);
    let contents = server_contents(&s, HADES).await;
    assert!(contents.contains(&"another run".to_string()), "but it is kept");
}

/// Two Steam libraries; the game's folder is `common/Indie` in the ones named in `installed`.
async fn two_libraries(s: &Server, name: &str, installed: &[usize]) -> (Pc, [PathBuf; 2]) {
    let mut libraries = [PathBuf::new(), PathBuf::new()];
    let pc = pc_with(s, name, |home| {
        libraries = [home.join("steam"), home.join("sd/library")];
        let folders = libraries.each_ref().map(|l| l.join("steamapps/common/Indie"));
        for n in installed {
            std::fs::create_dir_all(&folders[*n]).unwrap();
        }
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: libraries.iter().map(|l| ("steam".into(), l.clone())).collect(),
                windows: None,
            },
            games: [("Indie".into(), folders.map(|f| f.join("Saves")).to_vec())].into(),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    let saves = libraries.map(|l| l.join("steamapps/common/Indie/Saves/1.sav"));
    (pc, saves)
}

#[tokio::test]
async fn a_save_goes_into_the_library_the_game_is_in() {
    let s = server().await;
    let (desktop, there) = two_libraries(&s, "desktop", &[0]).await;
    write(&there[0], "level 3");
    desktop.agent.after_session("Indie", 60).await.unwrap();

    let (deck, here) = two_libraries(&s, "deck", &[1]).await;
    let outcome = deck.agent.sync_game("Indie", Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(
        (read(&here[0]), read(&here[1]).as_deref()),
        (None, Some("level 3"))
    );

    let (laptop, nowhere) = two_libraries(&s, "laptop", &[]).await;
    assert!(laptop.agent.sync_game("Indie", Mode::Background).await.is_err());
    assert_eq!((read(&nowhere[0]), read(&nowhere[1])), (None, None));
    assert_eq!(said(&laptop, "Indie").await, "placeMissing");
}

#[tokio::test]
async fn two_saves_for_one_place_are_not_chosen_between() {
    let s = server().await;
    let (pc, saves) = two_libraries(&s, "desktop", &[0, 1]).await;
    write(&saves[0], "left behind");
    write(&saves[1], "level 3");
    assert!(pc.agent.after_session("Indie", 60).await.is_err());
    assert!(pc.agent.sync_game("Indie", Mode::Background).await.is_err());
    assert_eq!(server_contents(&s, "Indie").await.len(), 0);
    assert_eq!(said(&pc, "Indie").await, "severalPlaces");

    // Steam says which library it is in.
    let library = saves[1].ancestors().nth(4).unwrap();
    std::fs::write(
        library.join("appmanifest_7.acf"),
        "\"AppState\"\n{\n\t\"appid\"\t\t\"7\"\n\t\"installdir\"\t\t\"Indie\"\n}\n",
    )
    .unwrap();
    pc.agent.after_session("Indie", 60).await.unwrap();
    assert_eq!(server_contents(&s, "Indie").await, ["level 3"]);
    assert_eq!(said(&pc, "Indie").await, "nothing");
}

/// The process's own memory cannot be read as a file, not even by root: as a file on a bad drive.
#[tokio::test]
async fn a_game_that_cannot_be_backed_up_says_so() {
    let s = server().await;
    let pc = pc(&s, "desktop", false).await;
    pc.write_save("level 1");
    pc.agent.after_session(GAME, 60).await.unwrap();
    let bad = pc.slot_file(1);
    std::os::unix::fs::symlink("/proc/self/mem", &bad).unwrap();
    assert!(pc.agent.after_session(GAME, 60).await.is_err());
    assert_eq!(said(&pc, GAME).await, "nothing", "once may be chance");
    assert!(pc.agent.sync_game(GAME, Mode::Background).await.is_err());
    assert_eq!(said(&pc, GAME).await, "backupFailed");
    std::fs::remove_file(&bad).unwrap();
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(said(&pc, GAME).await, "nothing");
}

/// A part of the saves is on a drive that is not there: what is left is not the new state of all
/// PCs, and it is no conflict either once the drive is back.
#[tokio::test]
async fn saves_without_the_part_on_a_missing_drive_do_not_follow_on_the_whole() {
    let s = server().await;
    let mut save = PathBuf::new();
    let mut library = PathBuf::new();
    let pc = pc_with(&s, "desktop", |home| {
        save = home.join(".config/Indie/options.sav");
        library = home.join("sd/library");
        let folder = library.join("steamapps/common/Indie/Saves");
        write(&folder.join("1.sav"), "level 3");
        write(&save, "options");
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![("steam".into(), library.clone())],
                windows: None,
            },
            games: [("Indie".into(), vec![folder, home.join(".config/Indie")])].into(),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    pc.agent.after_session("Indie", 60).await.unwrap();
    let head = s.game("Indie").await["head"].clone();
    let away = library.with_file_name("not mounted");
    std::fs::rename(&library, &away).unwrap();
    let outcome = pc.agent.sync_game("Indie", Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    assert_eq!(s.game("Indie").await["head"], head);
    std::fs::rename(&away, &library).unwrap();
    let outcome = pc.agent.sync_game("Indie", Mode::Background).await.unwrap();
    assert_eq!(outcome, Outcome::UpToDate);
    assert_eq!(s.game("Indie").await["head"], head);
}

/// A server from before these problems refuses a report with one (422), and with it everything
/// about the other games.
#[tokio::test]
async fn an_older_server_still_gets_the_report() {
    use axum::{Json, Router, http::StatusCode, routing::any};
    let s = server().await;
    let (pc, _) = two_libraries(&s, "laptop", &[0, 1]).await;
    for (library, content) in [("steam", "a"), ("sd/library", "b")] {
        let folder = pc.home.join(library).join("steamapps/common/Indie/Saves");
        write(&folder.join("1.sav"), content);
    }
    assert!(pc.agent.sync_game("Indie", Mode::Background).await.is_err());
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
    let older = any(async move |Json(report): Json<serde_json::Value>| {
        let kind = report["games"][0]["problem"]["kind"]
            .as_str()
            .unwrap()
            .to_string();
        let known = kind == "failed";
        tell.send(kind).unwrap();
        if known {
            StatusCode::OK
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().route(spielstand_protocol::paths::REPORT, older);
    tokio::spawn(axum::serve(listener, app).into_future());
    let mut agent = pc.agent.clone();
    agent.client = spielstand_agent::client::Client::new(&url, "token");
    agent.report().await.unwrap();
    assert_eq!(told.recv().await.as_deref(), Some("severalPlaces"));
    assert_eq!(told.recv().await.as_deref(), Some("failed"));
}

/// Options at home and levels in a library on a card, and a load of the head that the power cut
/// stopped after the options: where the two files are, the library, and the head.
async fn stopped_between_home_and_card(s: &Server) -> (Pc, [PathBuf; 2], PathBuf) {
    let mut there = vec![];
    for name in ["deck", "desktop"] {
        let mut files = [PathBuf::new(), PathBuf::new()];
        let mut library = PathBuf::new();
        let pc = pc_with(s, name, |home| {
            library = home.join("sd/library");
            let folders = [
                home.join(".config/Indie"),
                library.join("steamapps/common/Indie/Saves"),
            ];
            files = [folders[0].join("options.sav"), folders[1].join("1.sav")];
            std::fs::create_dir_all(&folders[1]).unwrap();
            let scanner = FakeScanner {
                anchors: Anchors {
                    home: home.to_path_buf(),
                    roots: vec![("steam".into(), library.clone())],
                    windows: None,
                },
                games: [("Indie".into(), folders.to_vec())].into(),
                ..Default::default()
            };
            (scanner, Sources::default())
        })
        .await;
        there.push((pc, files, library));
    }
    let (desktop, files, library) = there.pop().unwrap();
    let (deck, deck_files, _) = there.pop().unwrap();
    for state in ["old", "new"] {
        for file in &deck_files {
            write(file, &format!("{state} {}", file.file_name().unwrap().display()));
        }
        deck.agent.after_session("Indie", 60).await.unwrap();
        if state == "new" {
            desktop.cut_power_at(common::WRITTEN);
        }
        let synced = desktop.agent.sync_game("Indie", Mode::Background).await;
        assert_eq!(synced.is_err(), state == "new");
    }
    desktop.power_is_back();
    write(&files[1], "old 1.sav");
    (desktop, files, library)
}

/// The power went during a load, and the card is out when the PC is on again: the half that is
/// there is no state of this PC, and once the card is back the load is settled.
#[tokio::test]
async fn half_a_load_is_no_state_while_the_other_half_is_away() {
    let s = server().await;
    let (pc, files, library) = stopped_between_home_and_card(&s).await;
    let away = library.with_file_name("not inserted");
    std::fs::rename(&library, &away).unwrap();
    let _ = pc.agent.sync_game("Indie", Mode::Background).await;
    std::fs::rename(&away, &library).unwrap();
    let outcome = pc.agent.sync_game("Indie", Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(s.version_count("Indie").await, 2, "the half is no version");
    let now = files.each_ref().map(|f| read(f).unwrap());
    assert_eq!(now, ["new options.sav", "new 1.sav"]);
}

/// A game's folder left behind in one library, with an old save nobody backed up, while Steam says
/// that it is in the other one: a load changes only that one.
#[tokio::test]
async fn a_save_left_behind_in_another_library_stays_where_it_is() {
    let s = server().await;
    let (desktop, there) = two_libraries(&s, "desktop", &[0]).await;
    write(&there[0], "level 3");
    desktop.agent.after_session("Indie", 60).await.unwrap();
    let (deck, here) = two_libraries(&s, "deck", &[0, 1]).await;
    let steamapps = here[1].ancestors().nth(4).unwrap();
    std::fs::write(
        steamapps.join("appmanifest_7.acf"),
        "\"AppState\"\n{\n\t\"installdir\"\t\t\"Indie\"\n}\n",
    )
    .unwrap();
    deck.agent.sync_game("Indie", Mode::Background).await.unwrap();
    write(&here[0], "left behind");
    write(&there[0], "level 4");
    desktop.agent.after_session("Indie", 60).await.unwrap();
    let outcome = deck.agent.sync_game("Indie", Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(read(&here[1]).as_deref(), Some("level 4"));
    assert_eq!(read(&here[0]).as_deref(), Some("left behind"));
}

/// Said with the first backup that comes across it, by name; it does not go away by itself.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_save_that_cannot_be_stored_is_named() {
    use ludusavi::{
        path::StrictPath,
        resource::config::{Config, Root},
    };
    use std::os::unix::ffi::OsStrExt;
    let s = server().await;
    let pc = common::pc_with_scanner(&s, "desktop", |home| {
        let manifest = serde_yaml::from_str("Hades: { files: { <home>/Hades: {} } }").unwrap();
        let root = Root::new(
            home.to_string_lossy().to_string(),
            ludusavi::resource::manifest::Store::OtherHome,
        );
        let config = Config {
            roots: vec![root],
            ..Config::default()
        };
        let engine =
            spielstand_agent::engine::Ludusavi::with(config, manifest, StrictPath::from(home.join("app")));
        (std::sync::Arc::new(engine), Sources::default())
    })
    .await;
    let saves = pc.home.join("Hades");
    let odd = saves.join(std::ffi::OsStr::from_bytes(b"M\xfcller.sav"));
    write(&saves.join("1.sav"), "level 1");
    write(&odd, "level 2");
    pc.agent.sync_game(HADES, Mode::Background).await.unwrap_err();
    assert_eq!(said(&pc, HADES).await, "backupFailed");
    let message = serde_json::to_string(&pc.agent.problem(HADES)).unwrap();
    assert!(message.contains("M\u{fffd}ller.sav"), "{message}");
    assert_eq!(server_contents(&s, HADES).await, Vec::<String>::new());

    std::fs::rename(&odd, saves.join("2.sav")).unwrap();
    pc.agent.sync_game(HADES, Mode::Background).await.unwrap();
    assert_eq!(said(&pc, HADES).await, "nothing");
}
