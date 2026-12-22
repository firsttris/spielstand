//! What happens when a game is closed: its session is recorded, in a task of its own, as the
//! upload can take long and other games start and end meanwhile.

use std::{collections::BTreeMap, time::Instant};

use crate::{agent::Agent, daemon::Playing, emulators, running, sync::Mode};

/// The game this PC plays now, as other PCs are told: the one started last. A Switch title is
/// not among them, which one an emulator plays is not visible.
pub(crate) fn played_now(agent: &Agent, playing: &Playing) -> Option<String> {
    let seen = playing
        .lock()
        .unwrap()
        .iter()
        .filter(|(g, _)| emulators::title_id(g).is_none())
        .max_by_key(|(_, since)| **since)
        .map(|(g, _)| g.clone());
    seen.or_else(|| running::wrapped(&agent.dirs).into_iter().next())
}

/// A game was closed: records the session, then loads a state that arrived meanwhile.
async fn session_ended(agent: Agent, playing: Playing, game: String, started: Instant) {
    // Still among the running ones: the session is recorded before anyone else syncs it.
    if let Err(e) = agent.after_session(&game, started.elapsed().as_secs()).await {
        tracing::warn!("{game}: after session: {e:#}");
    }
    playing.lock().unwrap().remove(&game);
    // That told the server that nothing is played.
    if let Some(other) = played_now(&agent, &playing) {
        let _ = agent.client.presence(Some(&other)).await;
    }
    // A new state that arrived while the game was open was not loaded then; now it is.
    if let Err(e) = agent.sync_game(&game, Mode::Background).await {
        tracing::warn!("{game}: sync after session: {e:#}");
    }
}

/// The sessions being recorded. An upload can take long; what else starts and ends is seen all the
/// same.
#[derive(Default)]
pub(crate) struct Ending {
    tasks: tokio::task::JoinSet<()>,
    games: BTreeMap<tokio::task::Id, String>,
}

impl Ending {
    pub(crate) fn contains(&self, game: &str) -> bool {
        self.games.values().any(|g| g == game)
    }

    pub(crate) fn begin(&mut self, agent: &Agent, playing: &Playing, game: String, started: Instant) {
        let task = session_ended(agent.clone(), playing.clone(), game.clone(), started);
        self.games.insert(self.tasks.spawn(task).id(), game);
    }

    pub(crate) fn forget_done(&mut self, playing: &Playing) {
        while let Some(done) = self.tasks.try_join_next_with_id() {
            let id = done.as_ref().map_or_else(|e| e.id(), |(id, ())| *id);
            if let (Some(game), Err(_)) = (self.games.remove(&id), done) {
                playing.lock().unwrap().remove(&game);
            }
        }
    }
}
