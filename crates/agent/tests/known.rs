//! Whether the server knows what a disk holds decides what is done with it: without an answer
//! nothing is, and what the answer means is said before it is forgotten.

mod common;

use common::{
    GAME, Pc, Server,
    front::{Fault, Front},
    pc, server, server_contents,
};
use spielstand_agent::{Choice, Mode, Outcome};
use spielstand_protocol::paths;

/// v1 and v2 are versions; then another program puts v1 back.
async fn an_older_state_again(s: &Server) -> Pc {
    let desktop = pc(s, "desktop", false).await;
    for content in ["v1", "v2"] {
        desktop.write_save(content);
        desktop.agent.after_session(GAME, 60).await.unwrap();
    }
    desktop.write_save("v1");
    desktop
}

async fn sync(pc: &Pc) -> anyhow::Result<Outcome> {
    pc.agent.sync_game(GAME, Mode::Background).await
}

/// The server answers everything but whether it knows the state.
#[tokio::test]
async fn without_an_answer_the_state_is_kept_and_nothing_decided() {
    for fault in [502, 404] {
        let s = server().await;
        let mut desktop = an_older_state_again(&s).await;
        let head = s.game(GAME).await["head"].clone();
        let front = Front::of(&s, paths::KNOWN, Fault::Answers(fault)).await;
        front.between(&mut desktop);
        assert_eq!(sync(&desktop).await.unwrap(), Outcome::Offline);
        assert_eq!(s.game(GAME).await["head"], head);
        assert_eq!(desktop.read_save().as_deref(), Some("v1"));
        let kept = desktop.agent.store.pending().await.unwrap();
        assert_eq!(kept.len(), 1, "as a version that waits");
    }
}

#[tokio::test]
async fn that_a_newer_state_was_replaced_is_said_also_when_the_server_misses_it_at_first() {
    for path in [paths::OVERWRITES, paths::BASES] {
        let s = server().await;
        let mut desktop = an_older_state_again(&s).await;
        let front = Front::of(&s, path, Fault::Answers(502)).await;
        front.between(&mut desktop);
        let _ = sync(&desktop).await;
        front.repair();
        assert!(sync(&desktop).await.is_ok());
        assert_eq!(desktop.read_save().as_deref(), Some("v2"));
        let (alerts,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM alerts")
            .fetch_one(&s.state.db)
            .await
            .unwrap();
        assert_eq!(alerts, 1, "{path}");
    }
}

/// The version that was replaced is gone from the server: the report is refused each time.
#[tokio::test]
async fn a_report_the_server_refuses_does_not_stop_the_game() {
    let s = server().await;
    let mut desktop = an_older_state_again(&s).await;
    let front = Front::of(&s, paths::OVERWRITES, Fault::Answers(400)).await;
    front.between(&mut desktop);
    assert!(matches!(sync(&desktop).await.unwrap(), Outcome::Loaded(_)));
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
}

#[tokio::test]
async fn an_open_conflict_is_announced_once() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    sync(&deck).await.unwrap();
    let conflict = async |round: usize| {
        desktop.write_save(&format!("desktop {round}"));
        desktop.agent.after_session(GAME, 60).await.unwrap();
        deck.write_save(&format!("deck {round}"));
        for _ in 0..3 {
            assert!(matches!(sync(&deck).await.unwrap(), Outcome::Conflict { .. }));
        }
        deck.ui.notices.lock().unwrap().len()
    };
    assert_eq!(conflict(1).await, 1);
    deck.agent.answer_conflict(GAME, Choice::Theirs).await.unwrap();
    assert_eq!(conflict(2).await, 2, "the next one is new");
    assert_eq!(server_contents(&s, GAME).await.len(), 5);
}

/// The watcher uploaded the branch while the game ran and said nothing.
#[tokio::test]
async fn a_conflict_that_opened_quietly_is_announced_too() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    sync(&deck).await.unwrap();
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.write_save("deck");
    deck.agent.observe(GAME).await.unwrap();
    assert!(deck.ui.notices.lock().unwrap().is_empty());
    sync(&deck).await.unwrap();
    assert_eq!(deck.ui.notices.lock().unwrap().len(), 1);
}
