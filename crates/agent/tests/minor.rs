//! What is no progress is no new state and no conflict: the log a game writes next to its saves, and,
//! between two states, its settings. Nothing of it is lost either.

mod common;

use common::{GAME, Pc, Server, pc, pc_with, server, server_contents};
use spielstand_agent::{Choice, Mode, Outcome, engine::FakeScanner, settings::Sources};
use spielstand_core::portable::Anchors;

const SETTINGS: &str = "video.cfg";

async fn sync(pc: &Pc) -> Outcome {
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap()
}

async fn play(pc: &Pc, content: &str) {
    pc.write_save(content);
    pc.agent.after_session(GAME, 60).await.unwrap();
}

/// A PC where the manifest names `video.cfg` as settings.
async fn pc_with_settings(s: &Server, name: &str) -> Pc {
    pc_with(s, name, |home| {
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: [(GAME.to_string(), vec![home.join(".local/share/EldenRing")])].into(),
            config_files: vec![SETTINGS.into()],
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await
}

fn write_settings(pc: &Pc, content: &str) {
    std::fs::write(pc.save_file().with_file_name(SETTINGS), content).unwrap();
}

fn read_settings(pc: &Pc) -> Option<String> {
    std::fs::read_to_string(pc.save_file().with_file_name(SETTINGS)).ok()
}

async fn is_in_conflict(s: &Server) -> bool {
    s.game(GAME).await["conflict"] == true
}

async fn alerts(s: &Server) -> i64 {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM alerts")
        .fetch_one(&s.state.db)
        .await
        .unwrap();
    n
}

/// As Disney Dreamlight Valley does: a file comes, goes again, and the log grows. That looked like an
/// older save put back, and then like a conflict of the PC with itself.
#[tokio::test]
async fn a_log_that_comes_goes_and_grows_is_no_new_state() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    play(&desktop, "v1").await;
    for log in [Some("a"), None, Some("b"), Some("c"), None, Some("a")] {
        desktop.write_log(log);
        assert_eq!(desktop.agent.observe(GAME).await.unwrap(), Outcome::UpToDate);
        assert_eq!(sync(&desktop).await, Outcome::UpToDate);
        let ended = desktop.agent.after_session(GAME, 60).await.unwrap();
        assert_eq!(ended, Outcome::UpToDate);
    }
    assert_eq!(s.version_count(GAME).await, 1);
    assert_eq!(alerts(&s).await, 0);
    assert!(!is_in_conflict(&s).await);
}

#[tokio::test]
async fn the_log_is_backed_up_with_the_next_save() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    play(&desktop, "v1").await;
    desktop.write_log(Some("log"));
    play(&desktop, "v2").await;
    assert_eq!(s.version_count(GAME).await, 2);
    assert!(server_contents(&s, GAME).await.contains(&"log".to_string()));
}

/// Without the server and its cache the PC still knows what its state holds.
#[tokio::test]
async fn a_log_is_no_new_state_offline_either() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    play(&desktop, "v1").await;
    desktop.write_log(Some("log"));
    let synced = desktop.offline().sync_game(GAME, Mode::Background).await;
    assert_eq!(synced.unwrap(), Outcome::Offline);
    assert!(desktop.agent.store.pending().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_pc_with_another_log_follows_the_newer_state() {
    let s = server().await;
    let (desktop, deck) = (pc(&s, "desktop", false).await, pc(&s, "deck", false).await);
    play(&desktop, "v1").await;
    sync(&deck).await;
    deck.write_log(Some("of the deck"));
    play(&desktop, "v2").await;
    assert!(matches!(sync(&deck).await, Outcome::Loaded(_)));
    assert_eq!(deck.read_save().as_deref(), Some("v2"));
    assert!(!is_in_conflict(&s).await);
    assert!(
        server_contents(&s, GAME)
            .await
            .contains(&"of the deck".to_string())
    );
    // It goes on from there like any other PC.
    play(&deck, "v3").await;
    assert!(!is_in_conflict(&s).await);
    assert!(matches!(sync(&desktop).await, Outcome::Loaded(_)));
    assert_eq!(desktop.read_save().as_deref(), Some("v3"));
}

/// Other saves are a conflict as ever, whatever the log says.
#[tokio::test]
async fn progress_on_both_sides_is_still_a_question() {
    let s = server().await;
    let (desktop, deck) = (pc(&s, "desktop", false).await, pc(&s, "deck", false).await);
    play(&desktop, "v1").await;
    sync(&deck).await;
    play(&desktop, "desktop").await;
    deck.write_log(Some("log"));
    deck.write_save("deck");
    assert!(matches!(sync(&deck).await, Outcome::Conflict { .. }));
    assert_eq!(deck.read_save().as_deref(), Some("deck"));
    assert!(is_in_conflict(&s).await);
}

#[tokio::test]
async fn an_older_save_put_back_is_still_noticed() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    play(&desktop, "v1").await;
    play(&desktop, "v2").await;
    desktop.write_save("v1");
    assert!(matches!(sync(&desktop).await, Outcome::Loaded(_)));
    assert_eq!(alerts(&s).await, 1);
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
}

/// As Half-Life: Alyx on the Steam Machine: the same saves, other settings.
#[tokio::test]
async fn settings_alone_are_no_question() {
    let s = server().await;
    let desktop = pc_with_settings(&s, "desktop").await;
    let deck = pc_with_settings(&s, "deck").await;
    play(&desktop, "v1").await;
    sync(&deck).await;
    write_settings(&desktop, "desktop");
    play(&desktop, "v1").await;
    write_settings(&deck, "deck");
    assert!(matches!(sync(&deck).await, Outcome::Loaded(_)));
    assert_eq!(read_settings(&deck).as_deref(), Some("desktop"));
    assert!(!is_in_conflict(&s).await);
    assert!(deck.ui.asked.lock().unwrap().is_empty());
    let contents = server_contents(&s, GAME).await;
    assert!(contents.contains(&"deck".to_string()), "{contents:?}");
}

/// The branch is there from an agent that still asked.
#[tokio::test]
async fn an_open_conflict_about_settings_closes() {
    let s = server().await;
    let desktop = pc_with_settings(&s, "desktop").await;
    let deck = pc(&s, "deck", false).await;
    play(&desktop, "v1").await;
    sync(&deck).await;
    write_settings(&desktop, "desktop");
    play(&desktop, "v1").await;
    write_settings(&deck, "deck");
    assert!(matches!(sync(&deck).await, Outcome::Conflict { .. }));
    assert!(is_in_conflict(&s).await);
    let mut updated = deck;
    updated.agent.scanner = knowing_settings(&updated);
    assert!(matches!(sync(&updated).await, Outcome::Loaded(_)));
    assert!(!is_in_conflict(&s).await);
    assert_eq!(read_settings(&updated).as_deref(), Some("desktop"));
}

/// The disk of `pc`, looked at by an agent that knows the settings.
fn knowing_settings(pc: &Pc) -> std::sync::Arc<dyn spielstand_agent::engine::Scanner> {
    std::sync::Arc::new(FakeScanner {
        anchors: pc.agent.scanner.anchors(),
        games: [(GAME.to_string(), vec![pc.home.join(&pc.saves)])].into(),
        config_files: vec![SETTINGS.into()],
        ..Default::default()
    })
}

/// A PC that only backs up keeps its own settings, and nobody is asked about them.
#[tokio::test]
async fn in_backup_mode_settings_stay_and_are_kept() {
    let s = server().await;
    let desktop = pc_with_settings(&s, "desktop").await;
    let deck = pc_with_settings(&s, "deck").await;
    s.set_mode(GAME, Some("backup"), &[&desktop, &deck]).await;
    play(&desktop, "v1").await;
    deck.write_save("v1");
    sync(&deck).await;
    write_settings(&desktop, "desktop");
    play(&desktop, "v1").await;
    write_settings(&deck, "deck");
    sync(&deck).await;
    assert_eq!(read_settings(&deck).as_deref(), Some("deck"));
    assert!(!is_in_conflict(&s).await);
    assert!(server_contents(&s, GAME).await.contains(&"deck".to_string()));
}

/// Settings changed on one PC are a state like any other, and reach the others.
#[tokio::test]
async fn changed_settings_are_synced() {
    let s = server().await;
    let desktop = pc_with_settings(&s, "desktop").await;
    let deck = pc_with_settings(&s, "deck").await;
    play(&desktop, "v1").await;
    sync(&deck).await;
    write_settings(&desktop, "new");
    assert_eq!(sync(&desktop).await, Outcome::Uploaded);
    assert!(matches!(sync(&deck).await, Outcome::Loaded(_)));
    assert_eq!(read_settings(&deck).as_deref(), Some("new"));
}

/// A person who loads a version has the log of before kept too.
#[tokio::test]
async fn a_log_is_kept_before_a_person_loads_a_version() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    play(&desktop, "v1").await;
    let first = s.game(GAME).await["head"].as_str().unwrap().to_string();
    play(&desktop, "v2").await;
    desktop.write_log(Some("log"));
    desktop.agent.restore_version(GAME, &first).await.unwrap();
    assert_eq!(desktop.read_save().as_deref(), Some("v1"));
    assert!(server_contents(&s, GAME).await.contains(&"log".to_string()));
    let answered = desktop.agent.answer_conflict(GAME, Choice::Mine).await.unwrap();
    assert_eq!(answered, None);
}
