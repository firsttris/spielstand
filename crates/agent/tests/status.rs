//! What the tray shows follows the flows: the outbox it lists is the outbox on disk.

mod common;

use common::{GAME, pc, server};
use spielstand_agent::Outcome;

#[tokio::test]
async fn a_save_kept_while_offline_is_counted_in_the_outbox_at_once() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    desktop.write_save("level 1");
    let offline = desktop.offline();
    assert_eq!(offline.observe(GAME).await.unwrap(), Outcome::Offline);
    assert_eq!(desktop.agent.store.pending_count().await.unwrap(), 1);
    let outbox = desktop.agent.status.subscribe().borrow().outbox.clone();
    assert_eq!(outbox.get(GAME), Some(&1), "the tray shows {outbox:?}");
}
