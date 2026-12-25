//! Games with their own Wine prefix (Laufzeit, game folders): saves are found inside the prefix,
//! counted once despite linked profile folders, and land in the right prefix on another PC.
//! For Linux only.

#![cfg(unix)]

mod common;

use std::path::{Path, PathBuf};

use common::{Pc, Server, make_prefix, pc_with, server, syncthing_folder};
use spielstand_agent::{Choice, Mode, Outcome, engine::FakeScanner, settings::Sources};
use spielstand_core::portable::Anchors;
use spielstand_protocol::GameProblem;

const HADES: &str = "Hades";
const IN_PROFILE: &str = "AppData/Roaming/Supergiant Games/Hades";

fn laufzeit_config(home: &Path, games: &[(&str, PathBuf)]) -> PathBuf {
    library(home.join(".config/com.tristan.laufzeit/config.json"), games)
}

/// Laufzeit's `config.json` at `path`, with `games` in it.
fn library(path: PathBuf, games: &[(&str, PathBuf)]) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let games: Vec<serde_json::Value> = games
        .iter()
        .map(|(name, prefix)| {
            serde_json::json!({ "id": "x", "name": name, "exe_path": "/x.exe", "prefix_path": prefix,
                                "runner_id": "ge-proton", "notes": "" })
        })
        .collect();
    std::fs::write(
        &path,
        serde_json::json!({ "prefixes": [], "games": games }).to_string(),
    )
    .unwrap();
    path
}

fn scanner(home: &Path) -> FakeScanner {
    let mut profile_saves = std::collections::BTreeMap::new();
    profile_saves.insert(HADES.to_string(), IN_PROFILE.to_string());
    FakeScanner {
        anchors: Anchors {
            home: home.to_path_buf(),
            roots: vec![],
            windows: None,
        },
        profile_saves,
        ..Default::default()
    }
}

/// A PC with Laufzeit and Hades in `prefix` (relative to home), with the given profiles.
async fn laufzeit_pc(s: &Server, name: &str, prefix: &str, users: &[&str], stellwerk: bool) -> (Pc, PathBuf) {
    let mut at = PathBuf::new();
    let pc = pc_with(s, name, |home| {
        at = home.join(prefix);
        make_prefix(&at, users);
        let config = laufzeit_config(home, &[(HADES, at.clone())]);
        let stellwerk_dir = home.join(".local/share/stellwerk-agent");
        if stellwerk {
            std::fs::create_dir_all(&stellwerk_dir).unwrap();
            std::fs::write(stellwerk_dir.join("agent.json"), "{}").unwrap();
        }
        (
            scanner(home),
            Sources {
                laufzeit_configs: vec![config],
                stellwerk_dir: Some(stellwerk_dir),
            },
        )
    })
    .await;
    (pc, at)
}

fn write(prefix: &Path, user: &str, content: &str) -> PathBuf {
    let file = prefix
        .join("drive_c/users")
        .join(user)
        .join(IN_PROFILE)
        .join("Profile1.sav");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, content).unwrap();
    file
}

fn read(prefix: &Path, user: &str) -> Option<String> {
    std::fs::read_to_string(
        prefix
            .join("drive_c/users")
            .join(user)
            .join(IN_PROFILE)
            .join("Profile1.sav"),
    )
    .ok()
}

#[tokio::test]
async fn a_laufzeit_game_moves_to_a_prefix_elsewhere_on_another_pc() {
    let s = server().await;
    // Desktop: prefix in ~/Games, profile linked as Laufzeit does it.
    let (desktop, desktop_prefix) = laufzeit_pc(
        &s,
        "desktop",
        "Games/Hades/prefix",
        &["tristan->steamuser"],
        false,
    )
    .await;
    // Deck: the game on the SD card, a fresh prefix without saves yet.
    let (deck, deck_prefix) =
        laufzeit_pc(&s, "deck", "sd/Games/Hades/prefix", &["deck->steamuser"], false).await;

    write(&desktop_prefix, "steamuser", "run 1");
    desktop.agent.after_session(HADES, 60).await.unwrap();
    let detail = s.game(HADES).await;
    let files = s
        .files(detail["versions"][0]["meta"]["id"].as_str().unwrap())
        .await;
    assert_eq!(
        files.len(),
        1,
        "the linked profile does not count twice: {files:?}"
    );
    assert_eq!(
        files[0].path,
        format!("<prefix>/drive_c/users/<user>/{IN_PROFILE}/Profile1.sav")
    );

    assert!(
        deck.agent.games_to_follow().await.contains(&HADES.to_string()),
        "installed through Laufzeit, no saves yet: the deck follows it"
    );
    let outcome = deck.agent.prepare_launch(HADES).await;
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(read(&deck_prefix, "steamuser").as_deref(), Some("run 1"));
    assert_eq!(
        read(&deck_prefix, "deck").as_deref(),
        Some("run 1"),
        "seen through the link too"
    );
    let report = deck.agent.report().await.unwrap();
    let hades = report.games.iter().find(|g| g.game == HADES).unwrap();
    assert_eq!(hades.source.as_deref(), Some("laufzeit"));
    assert_eq!(hades.prefix.as_deref(), Some(deck_prefix.to_str().unwrap()));
    assert!(report.laufzeit);
}

/// Prefixr was Laufzeit's name until version 0.2; Laufzeit moves its config folder to its own on
/// the first start, also while the agent runs (laufzeit `src-tauri/src/migration.rs`).
#[tokio::test]
async fn the_library_is_found_before_and_after_laufzeit_moves_prefixrs_folder() {
    let s = server().await;
    let mut home_dir = PathBuf::new();
    let pc = pc_with(&s, "deck", |home| {
        home_dir = home.to_path_buf();
        let prefix = home.join("Games/Hades/prefix");
        make_prefix(&prefix, &["steamuser"]);
        library(
            home.join(".config/com.tristan.prefixr/config.json"),
            &[(HADES, prefix)],
        );
        let sources = Sources {
            laufzeit_configs: spielstand_agent::prefixes::laufzeit_configs(&home.join(".config"), home),
            stellwerk_dir: None,
        };
        (scanner(home), sources)
    })
    .await;
    let installed = std::collections::BTreeSet::new();
    assert!(
        pc.agent.report().await.unwrap().laufzeit,
        "Prefixr's folder, not moved yet"
    );
    assert!(pc.agent.installed_here(HADES, &installed));

    let config = home_dir.join(".config");
    std::fs::rename(
        config.join("com.tristan.prefixr"),
        config.join("com.tristan.laufzeit"),
    )
    .unwrap();
    assert!(pc.agent.report().await.unwrap().laufzeit, "Laufzeit's folder");
    assert!(
        pc.agent.installed_here(HADES, &installed),
        "the agent that was running follows the move"
    );
}

/// Prefixr as an AppImage, then Laufzeit as a Flatpak (as on a Steam Deck): Laufzeit's migration
/// moves only the folders under its own config folder, so the AppImage's `com.tristan.prefixr`
/// stays behind. Laufzeit's own library counts, not the old one it no longer reads.
#[test]
fn a_prefixr_folder_left_behind_does_not_hide_laufzeits_flatpak_library() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    library(
        home.join(".config/com.tristan.prefixr/config.json"),
        &[("Old Game", home.join("Old/prefix"))],
    );
    library(
        home.join(".var/app/io.github.firsttris.Laufzeit/config/com.tristan.laufzeit/config.json"),
        &[(HADES, home.join("Games/Hades/prefix"))],
    );
    let sources = Sources {
        laufzeit_configs: spielstand_agent::prefixes::laufzeit_configs(&home.join(".config"), home),
        stellwerk_dir: None,
    };
    let names: Vec<String> = sources
        .laufzeit_games()
        .unwrap_or_default()
        .into_iter()
        .map(|g| g.name)
        .collect();
    assert_eq!(names, vec![HADES.to_string()]);
}

#[tokio::test]
async fn game_folders_from_the_web_ui_are_searched_for_prefixes() {
    let s = server().await;
    let desktop = pc_with(&s, "desktop", |home| {
        make_prefix(&home.join("Games/Hades/pfx"), &["steamuser"]);
        (scanner(home), Sources::default())
    })
    .await;
    write(&desktop.home.join("Games/Hades/pfx"), "steamuser", "x");
    assert!(
        desktop.agent.scanner.save_files(HADES).unwrap().is_empty(),
        "not looked at yet"
    );

    let devices: serde_json::Value = s
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = devices[0]["id"].as_str().unwrap();
    let res = s
        .admin(reqwest::Method::PUT, &format!("/api/devices/{id}/settings"))
        .json(&serde_json::json!({ "gameFolders": ["~/Games"] }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    desktop.agent.refresh_settings().await;
    assert_eq!(desktop.agent.scanner.save_files(HADES).unwrap().len(), 1);
    desktop.agent.observe(HADES).await.unwrap();
    let report = desktop.agent.report().await.unwrap();
    assert_eq!(report.games[0].source.as_deref(), Some("gameFolder"));

    let bad = s
        .admin(reqwest::Method::PUT, &format!("/api/devices/{id}/settings"))
        .json(&serde_json::json!({ "gameFolders": ["relative/path"] }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), 400);
}

#[tokio::test]
async fn a_plain_wine_profile_named_after_the_user_lands_in_the_other_users_profile() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["tristan"], false).await;
    let (deck, deck_prefix) = laufzeit_pc(&s, "deck", "Games/Hades/prefix", &["deck"], false).await;
    write(&desktop_prefix, "tristan", "from tristan");
    desktop.agent.after_session(HADES, 60).await.unwrap();
    deck.agent.sync_game(HADES, Mode::Background).await.unwrap();
    assert_eq!(read(&deck_prefix, "deck").as_deref(), Some("from tristan"));
    assert!(!deck_prefix.join("drive_c/users/tristan").exists());
}

#[tokio::test]
async fn without_a_prefix_nothing_is_written_and_the_web_ui_can_choose_one() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    // The deck has the game in a prefix Laufzeit does not know and no game folder points at.
    let deck = pc_with(&s, "deck", |home| {
        make_prefix(&home.join("Other/Hades"), &["steamuser"]);
        (scanner(home), Sources::default())
    })
    .await;
    write(&desktop_prefix, "steamuser", "run 1");
    desktop.agent.after_session(HADES, 60).await.unwrap();

    assert!(deck.agent.sync_game(HADES, Mode::Background).await.is_err());
    assert_eq!(deck.agent.problem(HADES), Some(GameProblem::NoPrefix));
    deck.agent.report().await.unwrap();
    let detail = s.game(HADES).await;
    let deck_row = detail["locations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["deviceName"] == "deck")
        .unwrap()
        .clone();
    assert_eq!(deck_row["report"]["problem"]["kind"], "noPrefix");
    assert_eq!(
        deck_row["report"]["absent"], true,
        "as far as the deck can see, the game is not there"
    );
    assert!(
        deck.agent.status.subscribe().borrow().problems.is_empty(),
        "nor does the tray icon ask"
    );

    let res = s
        .admin(reqwest::Method::PUT, &format!("/api/games/{HADES}/prefix"))
        .json(&serde_json::json!({ "device": deck_row["deviceId"], "prefix": "~/Other/Hades" }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    deck.agent.refresh_settings().await;
    assert!(matches!(
        deck.agent.sync_game(HADES, Mode::Background).await.unwrap(),
        Outcome::Loaded(_)
    ));
    assert_eq!(
        read(&deck.home.join("Other/Hades"), "steamuser").as_deref(),
        Some("run 1")
    );
    assert_eq!(deck.agent.problem(HADES), None);
}

#[tokio::test]
async fn an_installed_game_without_a_prefix_waits_for_the_person() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    // Installed by a launcher, never started: no prefix, no saves.
    let deck = pc_with(&s, "deck", |home| {
        let mut disk = scanner(home);
        disk.games.insert(HADES.to_string(), vec![]);
        (disk, Sources::default())
    })
    .await;
    write(&desktop_prefix, "steamuser", "run 1");
    desktop.agent.after_session(HADES, 60).await.unwrap();

    assert!(deck.agent.sync_game(HADES, Mode::Background).await.is_err());
    let report = deck.agent.report().await.unwrap();
    let hades = report.games.iter().find(|g| g.game == HADES).unwrap();
    assert_eq!(
        (&hades.problem, hades.absent),
        (&Some(GameProblem::NoPrefix), false)
    );
}

#[tokio::test]
async fn a_pc_that_got_in_step_without_loading_no_longer_waits_for_the_person() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    // On the deck, Hades was added to Laufzeit but never started: its prefix does not exist yet.
    let (deck, deck_prefix) = laufzeit_pc(&s, "deck", "Games/Hades/prefix", &["steamuser"], false).await;
    std::fs::remove_dir_all(&deck_prefix).unwrap();
    write(&desktop_prefix, "steamuser", "run 1");
    desktop.agent.after_session(HADES, 60).await.unwrap();
    assert!(deck.agent.sync_game(HADES, Mode::Background).await.is_err());
    deck.agent.report().await.unwrap();
    let stuck = async || {
        let games = s.admin(reqwest::Method::GET, "/api/games").send().await.unwrap();
        games.json::<serde_json::Value>().await.unwrap()[0]["stuck"].clone()
    };
    assert_eq!(stuck().await, serde_json::json!(["deck"]));

    // The person plays there, and keeps the deck's state when asked.
    make_prefix(&deck_prefix, &["steamuser"]);
    write(&deck_prefix, "steamuser", "deck's run");
    deck.agent.after_session(HADES, 60).await.unwrap();
    deck.agent.answer_conflict(HADES, Choice::Mine).await.unwrap();
    assert_eq!(
        deck.agent.sync_game(HADES, Mode::Background).await.unwrap(),
        Outcome::UpToDate
    );
    deck.agent.report().await.unwrap();
    assert_eq!(
        stuck().await,
        serde_json::json!([]),
        "the deck holds the current state"
    );
}

#[tokio::test]
async fn two_laufzeit_games_of_the_same_title_are_a_question_not_a_guess() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    let deck = pc_with(&s, "deck", |home| {
        let a = home.join("A/Hades");
        let b = home.join("B/HADES");
        make_prefix(&a, &["steamuser"]);
        make_prefix(&b, &["steamuser"]);
        let config = laufzeit_config(home, &[(HADES, a), ("HADES", b)]);
        (
            scanner(home),
            Sources {
                laufzeit_configs: vec![config],
                stellwerk_dir: None,
            },
        )
    })
    .await;
    write(&desktop_prefix, "steamuser", "run 1");
    desktop.agent.after_session(HADES, 60).await.unwrap();
    assert!(deck.agent.sync_game(HADES, Mode::Background).await.is_err());
    assert!(matches!(
        deck.agent.problem(HADES),
        Some(GameProblem::SeveralPrefixes { candidates }) if candidates.len() == 2
    ));
}

#[tokio::test]
async fn stellwerk_gets_the_save_files_of_games_spielstand_syncs() {
    let s = server().await;
    let (desktop, prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["tristan->steamuser"], true).await;
    syncthing_folder(&desktop.home.join("Games"), "");
    let save = write(&prefix, "steamuser", "x");
    desktop.agent.observe(HADES).await.unwrap();
    desktop.agent.report().await.unwrap();
    let drop_in = desktop
        .home
        .join(".local/share/stellwerk-agent/ignore.d/spielstand.list");
    let listed: Vec<String> = std::fs::read_to_string(&drop_in)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    assert_eq!(listed, vec![save.canonicalize().unwrap().display().to_string()]);

    s.set_mode(HADES, Some("backup"), &[&desktop]).await;
    desktop.agent.report().await.unwrap();
    let listed = std::fs::read_to_string(&drop_in).unwrap();
    assert!(
        listed.lines().all(|l| l.starts_with('#')),
        "a game in backup mode stays with Stellwerk"
    );
}

/// Hades moved to a new prefix; the old one, still in Laufzeit's library under another entry,
/// holds an old save. The game's own prefix decides, not the number or order of save files:
/// the deck gets the current run, and the desktop's old prefix is neither backed up as Hades
/// nor touched.
#[tokio::test]
async fn an_old_prefix_with_an_old_save_does_not_win_over_the_games_own() {
    let s = server().await;
    let mut old = PathBuf::new();
    let mut own = PathBuf::new();
    let desktop = pc_with(&s, "desktop", |home| {
        own = home.join("Games/Hades/prefix");
        // Sorts after the own prefix: a tie used to pick it.
        old = home.join("Games/Old/Hades/prefix");
        make_prefix(&own, &["steamuser"]);
        make_prefix(&old, &["steamuser"]);
        let config = laufzeit_config(
            home,
            &[(HADES, own.clone()), ("Hades (before the move)", old.clone())],
        );
        (
            scanner(home),
            Sources {
                laufzeit_configs: vec![config],
                stellwerk_dir: None,
            },
        )
    })
    .await;
    let (deck, deck_prefix) = laufzeit_pc(&s, "deck", "sd/Games/Hades/prefix", &["steamuser"], false).await;
    write(&old, "steamuser", "old run, months ago");
    write(&own, "steamuser", "current run");

    desktop.agent.after_session(HADES, 60).await.unwrap();
    let contents = common::server_contents(&s, HADES).await;
    assert!(
        !contents.contains(&"old run, months ago".to_string()),
        "{contents:?}"
    );
    let outcome = deck.agent.prepare_launch(HADES).await;
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(read(&deck_prefix, "steamuser").as_deref(), Some("current run"));

    write(&deck_prefix, "steamuser", "played on the deck");
    deck.agent.after_session(HADES, 60).await.unwrap();
    let outcome = desktop.agent.prepare_launch(HADES).await;
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(read(&own, "steamuser").as_deref(), Some("played on the deck"));
    assert_eq!(
        read(&old, "steamuser").as_deref(),
        Some("old run, months ago"),
        "the old prefix is left alone"
    );
}

/// Every file below `dir`.
fn contents_below(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    entries
        .map(|e| e.unwrap().path())
        .flat_map(|p| match p.is_dir() {
            true => contents_below(&p),
            false => vec![std::fs::read_to_string(p).unwrap()],
        })
        .collect()
}

/// The game was once played with plain Wine (profile `deck`) and is now with Proton (`steamuser`):
/// two real folders with the same save. The one Proton uses is what gets backed up, because it
/// is the one a load writes to; the other one is left alone.
#[tokio::test]
async fn of_two_real_profiles_the_one_written_to_is_the_one_backed_up() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    let (deck, deck_prefix) =
        laufzeit_pc(&s, "deck", "Games/Hades/prefix", &["deck", "steamuser"], false).await;
    write(&deck_prefix, "deck", "plain Wine, long ago");
    write(&deck_prefix, "steamuser", "played on the deck");
    deck.agent.after_session(HADES, 60).await.unwrap();
    assert_eq!(common::server_contents(&s, HADES).await, ["played on the deck"]);

    desktop.agent.sync_game(HADES, Mode::Background).await.unwrap();
    write(&desktop_prefix, "steamuser", "played on the desktop");
    desktop.agent.after_session(HADES, 60).await.unwrap();
    let outcome = deck.agent.sync_game(HADES, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(
        read(&deck_prefix, "steamuser").as_deref(),
        Some("played on the desktop")
    );
    assert_eq!(
        read(&deck_prefix, "deck").as_deref(),
        Some("plain Wine, long ago")
    );
    assert!(contents_below(&deck.agent.dirs.trash()).is_empty());
    assert_eq!(
        deck.agent.sync_game(HADES, Mode::Background).await.unwrap(),
        Outcome::UpToDate
    );
}

/// A version without that save: neither profile may show it afterwards, so both go to the trash.
#[tokio::test]
async fn a_save_the_version_lacks_leaves_both_profiles_but_not_the_pc() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    let (deck, deck_prefix) =
        laufzeit_pc(&s, "deck", "Games/Hades/prefix", &["deck", "steamuser"], false).await;
    let other = write(&desktop_prefix, "steamuser", "x");
    std::fs::rename(&other, other.with_file_name("Profile2.sav")).unwrap();
    desktop.agent.after_session(HADES, 60).await.unwrap();
    let head = s.game(HADES).await["head"].as_str().unwrap().to_string();
    write(&deck_prefix, "deck", "plain Wine, long ago");
    write(&deck_prefix, "steamuser", "played on the deck");
    deck.agent.restore_version(HADES, &head).await.unwrap();
    assert_eq!(read(&deck_prefix, "steamuser"), None);
    let mut trashed = contents_below(&deck.agent.dirs.trash());
    trashed.sort();
    assert_eq!(trashed, ["plain Wine, long ago", "played on the deck"]);
}

/// The deck kept the game in step; then its drive with the game folder is not there.
#[tokio::test]
async fn a_game_whose_drive_is_gone_is_not_absent() {
    let s = server().await;
    let (desktop, _) = laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    let deck = pc_with(&s, "deck", |home| {
        make_prefix(&home.join("sd/Hades/pfx"), &["steamuser"]);
        (scanner(home), Sources::default())
    })
    .await;
    let devices: serde_json::Value = s
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let devices = devices.as_array().unwrap();
    let id = devices.iter().find(|d| d["name"] == "deck").unwrap()["id"]
        .as_str()
        .unwrap();
    let res = s
        .admin(reqwest::Method::PUT, &format!("/api/devices/{id}/settings"))
        .json(&serde_json::json!({ "gameFolders": ["~/sd"] }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    deck.agent.refresh_settings().await;
    write(&deck.home.join("sd/Hades/pfx"), "steamuser", "run 1");
    deck.agent.after_session(HADES, 60).await.unwrap();
    desktop.agent.sync_game(HADES, Mode::Background).await.unwrap();
    write(&desktop.home.join("Games/Hades/prefix"), "steamuser", "run 2");
    desktop.agent.after_session(HADES, 60).await.unwrap();

    std::fs::rename(deck.home.join("sd"), deck.home.join("ejected")).unwrap();
    deck.agent.configure_scanner();
    assert!(deck.agent.sync_game(HADES, Mode::Background).await.is_err());
    let report = deck.agent.report().await.unwrap();
    let hades = report.games.iter().find(|g| g.game == HADES).unwrap();
    assert_eq!(hades.problem, Some(GameProblem::NoPrefix));
    assert!(
        !hades.absent,
        "the deck had it a moment ago: its drive is not there"
    );
}

/// Laufzeit gets the game after the first try to load it; its prefix is not there (yet).
#[tokio::test]
async fn a_game_laufzeit_knows_is_not_absent() {
    let s = server().await;
    let (desktop, desktop_prefix) =
        laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    let deck = pc_with(&s, "deck", |home| {
        let config = laufzeit_config(home, &[]);
        let sources = Sources {
            laufzeit_configs: vec![config],
            stellwerk_dir: None,
        };
        (scanner(home), sources)
    })
    .await;
    write(&desktop_prefix, "steamuser", "run 1");
    desktop.agent.after_session(HADES, 60).await.unwrap();
    assert!(deck.agent.sync_game(HADES, Mode::Background).await.is_err());

    laufzeit_config(&deck.home, &[(HADES, deck.home.join("sd/Hades/prefix"))]);
    deck.agent.configure_scanner();
    // What the next catch-up looks at.
    for game in deck.agent.games_to_follow().await {
        let _ = deck.agent.sync_game(&game, Mode::Background).await;
    }
    let report = deck.agent.report().await.unwrap();
    let hades = report.games.iter().find(|g| g.game == HADES).unwrap();
    assert!(hades.problem.is_some());
    assert!(
        !hades.absent,
        "Laufzeit has it in its library: {:?}",
        hades.problem
    );
}

/// A game added to Laufzeit, or moved to another prefix there, while the agent runs.
#[tokio::test]
async fn what_laufzeit_changed_since_counts_when_a_session_ends_and_when_a_state_is_loaded() {
    let s = server().await;
    let (pc, old) = laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    let save = |prefix: &Path| {
        prefix
            .join("drive_c/users/steamuser")
            .join(IN_PROFILE)
            .join("1.sav")
    };
    let write = |prefix: &Path, state: &str| {
        std::fs::create_dir_all(save(prefix).parent().unwrap()).unwrap();
        std::fs::write(save(prefix), state).unwrap();
    };
    write(&old, "run 1");
    pc.agent.after_session(HADES, 60).await.unwrap();
    let first = s.game(HADES).await["head"].as_str().unwrap().to_string();

    // Played in the new one, the old one left where it was.
    let new = pc.home.join("sd/Hades/prefix");
    make_prefix(&new, &["steamuser"]);
    laufzeit_config(&pc.home, &[(HADES, new.clone())]);
    write(&new, "run 2");
    pc.agent.after_session(HADES, 60).await.unwrap();
    assert!(
        common::server_contents(&s, HADES)
            .await
            .contains(&"run 2".to_string())
    );

    // And moved again; the place of a load is read anew, and so is what it replaces.
    let newest = pc.home.join("ssd/Hades/prefix");
    make_prefix(&newest, &["steamuser"]);
    laufzeit_config(&pc.home, &[(HADES, newest.clone())]);
    write(&newest, "run 3");
    pc.agent.restore_version(HADES, &first).await.unwrap();
    assert_eq!(std::fs::read_to_string(save(&newest)).unwrap(), "run 1");
    assert_eq!(std::fs::read_to_string(save(&new)).unwrap(), "run 2");
    assert!(
        common::server_contents(&s, HADES)
            .await
            .contains(&"run 3".to_string())
    );
}

/// Half a library, while Laufzeit writes it, takes no game's prefix away.
#[tokio::test]
async fn a_library_that_is_being_written_changes_nothing() {
    let s = server().await;
    let (pc, prefix) = laufzeit_pc(&s, "desktop", "Games/Hades/prefix", &["steamuser"], false).await;
    let config = laufzeit_config(&pc.home, &[(HADES, prefix.clone())]);
    std::fs::write(config, "{ \"prefixes\": [").unwrap();
    let save = prefix
        .join("drive_c/users/steamuser")
        .join(IN_PROFILE)
        .join("1.sav");
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(&save, "run 1").unwrap();
    let outcome = pc.agent.after_session(HADES, 60).await.unwrap();
    assert_eq!(outcome, Outcome::Uploaded);
}
