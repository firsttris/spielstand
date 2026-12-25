//! A file keeps its name between PCs that spell, link or anchor its folder in different ways: what
//! is the same is no conflict, and what is loaded lands where the game looks. With the real
//! command line and Ludusavi's lookup where the finding matters.
//! For Linux only.

#![cfg(unix)]

mod common;

use std::path::Path;

use common::{GAME, Pc, cli::Cli, make_prefix, pc_in_prefix, server, server_contents};
use spielstand_agent::{Mode, Outcome};
use spielstand_core::pack::{self, Source};

const MANIFEST: &str = "Hades:\n  files:\n    <winDocuments>/My Games/Hades:\n      tags: [save]\n";
const PREFIX: &str = "Games/Hades/pfx";
const HADES: &str = "Hades";

/// Sets the folders every PC looks for games in.
async fn look_in_games(s: &common::Server) {
    let get = s
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap();
    let devices: serde_json::Value = get.json().await.unwrap();
    for device in devices.as_array().unwrap() {
        let path = format!("/api/devices/{}/settings", device["id"].as_str().unwrap());
        let put = s.admin(reqwest::Method::PUT, &path);
        let put = put.json(&serde_json::json!({ "gameFolders": ["~/Games"] }));
        assert!(put.send().await.unwrap().status().is_success());
    }
}

async fn wine_pc(s: &common::Server, name: &str, users: &[&str]) -> Cli {
    let pc = Cli::named(s, name, MANIFEST).await;
    make_prefix(&pc.home.join(PREFIX), users);
    look_in_games(s).await;
    // Fetches these settings, which `sync` leaves to the service.
    assert!(pc.run(&["games"]).await.ok);
    pc
}

fn documents(user: &str) -> String {
    format!("{PREFIX}/drive_c/users/{user}/Documents")
}

async fn sync(pc: &Cli) -> String {
    let ran = pc.run(&["sync", HADES]).await;
    assert!(ran.ok, "{} {}", ran.stdout, ran.stderr);
    let conflict = pc.run(&["conflict", HADES, "mine"]).await;
    assert!(!conflict.ok, "a conflict: {}", conflict.stdout);
    ran.stdout
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap().flatten();
    let mut names: Vec<String> = entries.map(|e| e.file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_spelled_differently_is_the_same_folder() {
    let s = server().await;
    let desktop = wine_pc(&s, "desktop", &["steamuser"]).await;
    let deck = wine_pc(&s, "deck", &["steamuser"]).await;
    let docs = documents("steamuser");
    let (on_desktop, on_deck) = (
        format!("{docs}/My Games/Hades/a.sav"),
        format!("{docs}/my games/hades/a.sav"),
    );
    desktop.save(&on_desktop, "day 1");
    sync(&desktop).await;
    deck.save(&on_deck, "day 1");
    sync(&deck).await;
    assert_eq!(s.version_count(HADES).await, 1, "the same saves are one version");

    desktop.save(&on_desktop, "day 2");
    sync(&desktop).await;
    sync(&deck).await;
    assert_eq!(deck.read(&on_deck).as_deref(), Some("day 2"));
    assert_eq!(names(&deck.home.join(&docs)), ["my games"], "no second folder");

    deck.save(&on_deck, "day 3");
    deck.save(&format!("{docs}/my games/hades/b.sav"), "new slot");
    sync(&deck).await;
    sync(&desktop).await;
    assert_eq!(desktop.read(&on_desktop).as_deref(), Some("day 3"));
    let new = format!("{docs}/My Games/Hades/b.sav");
    assert_eq!(desktop.read(&new).as_deref(), Some("new slot"));
}

/// Loads by an agent before this left one: the game goes on in one folder, and which one only the
/// person knows.
#[tokio::test(flavor = "multi_thread")]
async fn two_spellings_with_different_saves_are_a_question() {
    let s = server().await;
    let deck = wine_pc(&s, "deck", &["steamuser"]).await;
    let docs = documents("steamuser");
    let (loaded, played) = (
        format!("{docs}/My Games/Hades/a.sav"),
        format!("{docs}/my games/Hades/a.sav"),
    );
    deck.save(&loaded, "day 1");
    sync(&deck).await;
    deck.save(&played, "day 1");
    sync(&deck).await;
    assert_eq!(s.version_count(HADES).await, 1, "a copy makes no difference");

    deck.save(&played, "day 2");
    let ran = deck.run(&["sync", HADES]).await;
    assert!(!ran.ok, "{}", ran.stdout);
    assert!(
        ran.stderr.contains("/My Games/") && ran.stderr.contains("/my games/"),
        "both are named: {}",
        ran.stderr
    );
    assert_eq!(deck.read(&loaded).as_deref(), Some("day 1"));
    assert_eq!(deck.read(&played).as_deref(), Some("day 2"));

    std::fs::remove_file(deck.home.join(&loaded)).unwrap();
    sync(&deck).await;
    assert!(server_contents(&s, HADES).await.contains(&"day 2".to_string()));
}

/// Plain Wine links the profile's `Documents` to the home's.
#[tokio::test(flavor = "multi_thread")]
async fn a_linked_documents_folder_is_the_one_in_the_prefix_elsewhere() {
    let s = server().await;
    let wine = wine_pc(&s, "wine", &["tristan"]).await;
    std::fs::create_dir_all(wine.home.join("Documents")).unwrap();
    std::os::unix::fs::symlink(wine.home.join("Documents"), wine.home.join(documents("tristan"))).unwrap();
    let proton = wine_pc(&s, "proton", &["steamuser"]).await;
    let (on_wine, on_proton) = (
        "Documents/My Games/Hades/a.sav",
        format!("{}/My Games/Hades/a.sav", documents("steamuser")),
    );
    wine.save(on_wine, "day 1");
    sync(&wine).await;
    sync(&proton).await;
    assert_eq!(proton.read(&on_proton).as_deref(), Some("day 1"));
    proton.save(&on_proton, "day 2");
    sync(&proton).await;
    sync(&wine).await;
    assert_eq!(wine.read(on_wine).as_deref(), Some("day 2"));
    assert!(wine.home.join(documents("tristan")).is_symlink(), "still a link");
    assert_eq!(s.version_count(HADES).await, 2);
}

const NATIVE: &str = "Games/Native";

/// A PC with the game in `~/Games`, which is not one of its game folders yet.
async fn native(s: &common::Server, name: &str) -> Pc {
    let pc = common::pc_with(s, name, |home| {
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                ..Default::default()
            },
            games: [(GAME.to_string(), vec![home.join(NATIVE)])].into(),
            ..Default::default()
        };
        (scanner, Default::default())
    })
    .await;
    Pc {
        saves: NATIVE.into(),
        ..pc
    }
}

#[tokio::test]
async fn a_game_folder_added_later_renames_nothing() {
    let s = server().await;
    let (desktop, deck) = (native(&s, "desktop").await, native(&s, "deck").await);
    desktop.write_save("day 1");
    desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    let first = desktop.agent.store.base(GAME).await.unwrap().unwrap().version;
    desktop.write_save("day 2");
    desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();

    look_in_games(&s).await;
    desktop.agent.refresh_settings().await;
    let again = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!((again, s.version_count(GAME).await), (Outcome::UpToDate, 2));
    desktop.agent.restore_version(GAME, &first).await.unwrap();
    assert_eq!(desktop.read_save().as_deref(), Some("day 1"));

    // What is new there goes to a PC without game folders as well.
    desktop.write_slot(1, "new slot");
    desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    let head = desktop.agent.store.base(GAME).await.unwrap().unwrap().version;
    let files = s.files(&head).await;
    assert!(
        files.iter().all(|f| f.path.starts_with("<home>/Games/")),
        "{files:?}"
    );
}

/// The agent before did not note the names, and called a linked file after the home.
#[tokio::test]
async fn a_base_from_before_is_not_renamed_until_the_saves_change() {
    let s = server().await;
    let deck = pc_in_prefix(&s, "deck", "my games").await;
    let docs = deck.home.join("pfx/drive_c/users/steamuser/Documents");
    std::fs::rename(&docs, deck.home.join("Documents")).unwrap();
    std::os::unix::fs::symlink(deck.home.join("Documents"), &docs).unwrap();
    deck.write_save("day 1");
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    // As the older agent backed it up: called by its real path only.
    let base = deck.agent.store.base(GAME).await.unwrap().unwrap().version;
    let mut meta = deck.agent.client.meta(&base).await.unwrap();
    let source = Source {
        portable: "<home>/Documents/my games/ER0000.sl2".into(),
        path: deck.save_file(),
    };
    let blob = deck.home.join("blob");
    let packed = pack::pack(&[source], &blob).unwrap();
    meta.parent = Some(base);
    meta.id = spielstand_core::new_version_id(chrono::Utc::now());
    meta.files = packed.files;
    meta.content_hash = packed.content_hash;
    meta.blob_sha256 = packed.blob_sha256;
    meta.blob_size = packed.blob_size;
    deck.agent.store.record(&meta, &blob).await.unwrap();
    let db = format!("sqlite://{}", deck.agent.dirs.db().display());
    let db = sqlx::SqlitePool::connect(&db).await.unwrap();
    sqlx::query("DELETE FROM file_names").execute(&db).await.unwrap();

    let base = || async { deck.agent.store.base(GAME).await.unwrap().unwrap().version };
    let synced = deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!((synced, base().await), (Outcome::UpToDate, meta.id));

    deck.write_save("day 2");
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    let files = s.files(&base().await).await;
    assert!(files[0].path.starts_with("<prefix>/"), "{files:?}");
}

/// Every plain prefix links to the same documents; the game's saves are in one of them.
#[test]
fn a_file_another_prefix_links_to_is_called_after_the_home() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let linked = |prefix: &str, link: bool| {
        let user = home.join(prefix).join("drive_c/users/t");
        make_prefix(&home.join(prefix), &["t"]);
        match link {
            true => std::os::unix::fs::symlink(home.join("Documents"), user.join("Documents")).unwrap(),
            false => std::fs::create_dir_all(user.join("Documents")).unwrap(),
        }
        user.join("Documents")
    };
    std::fs::create_dir_all(home.join("Documents")).unwrap();
    std::fs::write(home.join("Documents/other"), "x").unwrap();
    let (own, plain) = (linked("own", false), linked("plain", true));
    for name in ["a", "b"] {
        std::fs::write(own.join(name), name).unwrap();
    }
    let scanner = spielstand_agent::engine::FakeScanner {
        anchors: spielstand_core::portable::Anchors {
            home,
            ..Default::default()
        },
        games: [(GAME.to_string(), vec![own, plain])].into(),
        ..Default::default()
    };
    let found = spielstand_agent::disk::find(&scanner, GAME, &Default::default());
    let mut called: Vec<String> = found.sources.into_iter().map(|s| s.portable).collect();
    called.sort();
    let in_prefix = "<prefix>/drive_c/users/<user>/Documents";
    assert_eq!(
        called,
        [
            "<home>/Documents/other".to_string(),
            format!("{in_prefix}/a"),
            format!("{in_prefix}/b")
        ]
    );
}
