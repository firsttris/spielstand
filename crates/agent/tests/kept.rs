//! The server lost a version that is not on any disk any more: the PC that made it has its package
//! for 30 days, and sends it again when it plays something else on it or loses it. It is no more than
//! kept.

mod common;

use common::*;
use spielstand_agent::{Mode, Outcome};

/// "old" is what the mirror has; "newest" came after it, and its version is returned.
async fn two_states(s: &Server) -> (Pc, String, String) {
    let pc = pc(s, "desktop", false).await;
    let mut versions = vec![];
    for state in ["old", "newest"] {
        pc.write_save(state);
        pc.agent.sync_game(GAME, Mode::Background).await.unwrap();
        versions.push(s.game(GAME).await["head"].as_str().unwrap().to_string());
    }
    let newest = versions.pop().unwrap();
    (pc, versions.pop().unwrap(), newest)
}

/// The server is what a mirror that ends with `head` brings back.
async fn rebuilt_from(s: &Server, head: &str) {
    for query in [
        "DELETE FROM device_bases WHERE ?1 != ''",
        "UPDATE games SET head = ?1",
        "DELETE FROM versions WHERE id != ?1",
    ] {
        sqlx::query(query).bind(head).execute(&s.state.db).await.unwrap();
    }
}

async fn play_offline(pc: &Pc, state: &str) {
    pc.write_save(state);
    let outcome = pc.offline().after_session(GAME, 60).await.unwrap();
    assert_eq!(outcome, Outcome::Offline);
}

/// It was on the disk only while there was no server, so nobody noticed that it was missing.
#[tokio::test]
async fn a_lost_state_that_was_played_on_is_a_version_again() {
    let s = server().await;
    let (pc, old, newest) = two_states(&s).await;
    rebuilt_from(&s, &old).await;
    play_offline(&pc, "next").await;

    pc.agent.flush().await.unwrap();
    assert_eq!(server_contents(&s, GAME).await, ["old", "next", "newest"]);
    let detail = s.game(GAME).await;
    assert_eq!(detail["head"], old.as_str(), "nobody chose yet");
    let next = pc.agent.store.base(GAME).await.unwrap().unwrap().version;
    assert_eq!(detail["openBranches"], serde_json::json!([next]));
    let versions = detail["versions"].as_array().unwrap();
    let parent =
        |id: &str| versions.iter().find(|v| v["meta"]["id"] == id).unwrap()["meta"]["parent"].clone();
    assert_eq!((parent(&next), parent(&newest)), (newest.into(), old.into()));
    assert_eq!(pc.agent.store.pending_count().await.unwrap(), 0);
}

#[tokio::test]
async fn a_lost_state_that_another_program_replaced_is_a_version_again() {
    let s = server().await;
    let (pc, old, newest) = two_states(&s).await;
    rebuilt_from(&s, &old).await;
    pc.write_save("old");

    pc.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(server_contents(&s, GAME).await, ["old", "newest"]);
    let detail = s.game(GAME).await;
    assert_eq!(detail["head"], old.as_str());
    assert_eq!(detail["conflict"], false);
    assert_eq!(detail["alerts"][0]["lostVersion"], newest.as_str(), "{detail}");
}

/// The state it was loaded instead of waits for its upload and was played on it.
#[tokio::test]
async fn a_lost_state_that_a_person_loaded_again_stays_on_the_disk() {
    let s = server().await;
    let (pc, old, newest) = two_states(&s).await;
    s.accept_uploads(&pc, false);
    pc.write_save("old and more");
    pc.agent.restore_version(GAME, &newest).await.unwrap();
    assert_eq!(pc.agent.store.pending_count().await.unwrap(), 1);
    rebuilt_from(&s, &old).await;
    s.accept_uploads(&pc, true);

    pc.agent.flush().await.unwrap();
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(pc.read_save().as_deref(), Some("newest"));
    let detail = s.game(GAME).await;
    assert_eq!(
        (&detail["head"], &detail["conflict"]),
        (&newest.into(), &false.into())
    );
    assert_eq!(server_contents(&s, GAME).await, ["old", "old and more", "newest"]);
}

/// The other PC still has the state on its disk, and only learns here that what grew from it waits.
#[tokio::test]
async fn a_pc_with_a_state_that_was_sent_again_waits_for_the_choice_too() {
    let s = server().await;
    let (desktop, old, newest) = two_states(&s).await;
    let deck = pc(&s, "deck", false).await;
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(deck.read_save().as_deref(), Some("newest"));
    rebuilt_from(&s, &old).await;
    play_offline(&desktop, "next").await;
    desktop.agent.flush().await.unwrap();

    let outcome = deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    assert_eq!(deck.read_save().as_deref(), Some("newest"));
    assert_eq!(
        deck.agent.store.base(GAME).await.unwrap().unwrap().version,
        newest
    );
}

/// The report goes only once the server has the version: else it would be refused, and forgotten.
#[tokio::test]
async fn a_replaced_state_is_reported_also_if_sending_it_failed_at_first() {
    let s = server().await;
    let (pc, old, newest) = two_states(&s).await;
    rebuilt_from(&s, &old).await;
    pc.write_save("old");

    s.accept_uploads(&pc, false);
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap_err();
    assert_eq!(pc.agent.store.base(GAME).await.unwrap().unwrap().version, newest);
    s.accept_uploads(&pc, true);
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap();
    let detail = s.game(GAME).await;
    assert_eq!(detail["alerts"][0]["lostVersion"], newest.as_str(), "{detail}");
    assert_eq!(pc.agent.store.base(GAME).await.unwrap().unwrap().version, old);
}

/// Retention decided that; what the server knows to be gone does not come back.
#[tokio::test]
async fn a_removed_version_is_not_sent_again() {
    let s = server().await;
    let (pc, old, newest) = two_states(&s).await;
    rebuilt_from(&s, &old).await;
    sqlx::query("INSERT INTO removed_versions (id, game, parent) VALUES (?, ?, ?)")
        .bind(&newest)
        .bind(GAME)
        .bind(&old)
        .execute(&s.state.db)
        .await
        .unwrap();
    play_offline(&pc, "next").await;

    pc.agent.flush().await.unwrap();
    assert_eq!(server_contents(&s, GAME).await, ["old", "next"]);
}

/// The upload that comes first fails: both wait, and go up the next time.
#[tokio::test]
async fn a_lost_state_waits_like_the_one_played_on_it() {
    let s = server().await;
    let (pc, old, _) = two_states(&s).await;
    rebuilt_from(&s, &old).await;
    play_offline(&pc, "next").await;

    s.accept_uploads(&pc, false);
    assert!(pc.agent.flush().await.is_err());
    assert_eq!(pc.agent.store.pending_count().await.unwrap(), 2);
    s.accept_uploads(&pc, true);
    pc.agent.flush().await.unwrap();
    assert_eq!(server_contents(&s, GAME).await, ["old", "next", "newest"]);
}

#[tokio::test]
async fn the_package_a_waiting_version_was_played_on_stays() {
    let s = server().await;
    let (pc, _, newest) = two_states(&s).await;
    assert!(pc.agent.store.needs_package(&newest).await.unwrap());
    play_offline(&pc, "next").await;
    assert!(pc.agent.store.needs_package(&newest).await.unwrap());
    pc.agent.flush().await.unwrap();
    assert!(!pc.agent.store.needs_package(&newest).await.unwrap());
}

/// The note of what a package holds goes with the package.
#[tokio::test]
async fn nothing_is_left_of_a_package_that_was_removed() {
    let s = server().await;
    let (pc, _, _) = two_states(&s).await;
    let dirs = &pc.agent.dirs;
    let count = |dir: std::path::PathBuf| std::fs::read_dir(dir).unwrap().count();
    assert_eq!((count(dirs.cache()), count(dirs.cached_versions())), (2, 2));
    let day = std::time::Duration::from_secs(24 * 3600);
    let later = std::time::SystemTime::now() + 40 * day;
    pc.agent.tidy_at(later - day).await.unwrap();
    pc.agent.tidy_at(later).await.unwrap();
    assert_eq!((count(dirs.cache()), count(dirs.cached_versions())), (1, 1));
}
