//! Telling the person about a conflict in the background: once when it opens, not at every
//! catch-up while it waits for an answer. The tray and the web UI show it all the time.

use crate::{agent::Agent, lang::pick, say};

impl Agent {
    /// Remembers whether a conflict about `game` is open; `None`: a flow could not tell.
    pub(crate) fn note_conflict(&self, game: &str, open: Option<bool>) {
        self.status.set_conflict(game, open);
        if open == Some(false) {
            self.conflicts_told.lock().unwrap().remove(game);
        }
    }

    /// Says that `game` was played on two PCs, unless that was said about this conflict.
    pub(crate) async fn announce_conflict(&self, game: &str) {
        if !self.conflicts_told.lock().unwrap().insert(game.to_string()) {
            return;
        }
        self.ui
            .info(
                &say!("{game}: auf zwei PCs gespielt", "{game}: played on two PCs"),
                pick(
                    "Beide Stände sind gesichert. Wähle in der Web-UI, wie es weitergeht.",
                    "Both states are saved. Choose in the web UI how it goes on.",
                ),
            )
            .await;
    }
}
