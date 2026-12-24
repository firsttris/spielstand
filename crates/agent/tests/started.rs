//! A game the service saw start without the launch option: the person is told, the game is not
//! touched.

mod common;

use common::{GAME, pc, server};
use spielstand_agent::{Mode, lang::pick};

#[tokio::test]
async fn a_start_on_an_older_state_is_said_and_nothing_is_written() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("day 1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    desktop.write_save("day 2");
    desktop.agent.after_session(GAME, 60).await.unwrap();

    // The deck's service sees the game start before it loaded day 2.
    deck.agent.game_started(GAME).await;
    let notices = deck.ui.notices.lock().unwrap().clone();
    assert_eq!(
        notices,
        [format!(
            "{GAME}: {}",
            pick("neuerer Stand nicht geladen", "newer state not loaded")
        )]
    );
    assert_eq!(
        deck.read_save().as_deref(),
        Some("day 1"),
        "the running game is not touched"
    );

    // In step, nothing is said.
    desktop.agent.game_started(GAME).await;
    assert!(desktop.ui.notices.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_start_while_another_pc_plays_warns() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("day 1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    desktop.agent.client.presence(Some(GAME)).await.unwrap();

    deck.agent.game_started(GAME).await;
    assert_eq!(
        deck.ui.notices.lock().unwrap().clone(),
        [format!("{GAME} on desktop")]
    );
}

#[tokio::test]
async fn in_back_up_only_mode_nothing_is_behind() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    s.set_mode(GAME, Some("backup"), &[&desktop, &deck]).await;
    desktop.write_save("day 1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    // Another program brought day 1 to the deck; then the desktop played on.
    deck.write_save("day 1");
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    desktop.write_save("day 2");
    desktop.agent.after_session(GAME, 60).await.unwrap();

    deck.agent.game_started(GAME).await;
    assert!(
        deck.ui.notices.lock().unwrap().is_empty(),
        "nothing is ever loaded here, so nothing was missed"
    );
}

#[tokio::test]
async fn a_pc_whose_own_newer_state_waits_to_be_uploaded_is_not_behind() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("day 1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    // Played offline: day 2 waits in the outbox, the server still has day 1 from this PC.
    desktop.write_save("day 2");
    desktop.offline().after_session(GAME, 60).await.unwrap();

    // Back online, the service sees the game start before the outbox went up.
    desktop.agent.game_started(GAME).await;
    assert!(
        desktop.ui.notices.lock().unwrap().is_empty(),
        "nothing newer is on the server: {:?}",
        desktop.ui.notices.lock().unwrap()
    );
}
