//! What the server says over the live connection, and what the service does then.

use spielstand_protocol::{ServerMessage, Trigger};
use tokio::sync::{Notify, mpsc};

use crate::{
    agent::Agent,
    gate::{self, Refusal},
    lang::pick,
    say,
    sync::Mode,
    update,
};

use super::{Playing, any_game_runs, busy, report};

pub(super) async fn on_message(agent: &Agent, message: ServerMessage, playing: &Playing, look: &Notify) {
    let result = match message {
        ServerMessage::NewHead { game, .. }
            if !busy(agent, &game, playing) && agent.follows_game(&game).await =>
        {
            let result = agent.sync_game(&game, Mode::Background).await.map(|_| ());
            report(agent).await;
            result
        }
        ServerMessage::Restore { game, version } => {
            let result = agent.restore_version(&game, &version).await;
            if let Err(Some(Refusal::GameRuns)) = result.as_ref().map_err(gate::refusal) {
                agent
                    .ui
                    .info(
                        &say!("{game} läuft gerade", "{game} is running"),
                        pick(
                            "Der Stand wurde nicht geladen. Beende das Spiel und versuche es erneut.",
                            "The state was not loaded. Quit the game and try again.",
                        ),
                    )
                    .await;
            }
            report(agent).await;
            result
        }
        ServerMessage::BackUp { game } => back_up_now(agent, &game).await,
        ServerMessage::Update => {
            let result = update(agent, playing).await;
            if let Err(e) = &result {
                agent
                    .ui
                    .info(pick(NOT_UPDATED.0, NOT_UPDATED.1), &format!("{e:#}"))
                    .await;
            }
            result
        }
        // The server sends the settings on every connection; only changed ones (game folders,
        // custom games, prefix choices) can reveal saves the last scan did not see.
        ServerMessage::Settings { settings } => {
            if agent.apply_settings(settings) {
                // Not awaited: looking waits while a game runs (see `keep_looking`).
                look.notify_one();
                report(agent).await;
            }
            Ok(())
        }
        _ => Ok(()),
    };
    if let Err(e) = result {
        tracing::warn!("server message: {e:#}");
    }
}

const NOT_UPDATED: (&str, &str) = (
    "Spielstand-Agent nicht aktualisiert",
    "Spielstand agent not updated",
);

pub(super) async fn not_updated(agent: &Agent) {
    agent
        .ui
        .info(
            pick(NOT_UPDATED.0, NOT_UPDATED.1),
            pick(
                "Gerade läuft ein Spiel. Beende es und versuche es erneut.",
                "A game is running. Quit it and try again.",
            ),
        )
        .await;
}

/// Never while a game runs: its saves are backed up when it ends, by this agent. Nor while a save
/// is being written: the new program takes this one's place at once.
pub(super) async fn update(agent: &Agent, playing: &Playing) -> anyhow::Result<()> {
    if any_game_runs(agent, playing) {
        not_updated(agent).await;
        return Ok(());
    }
    let exe = update::current_exe()?;
    let binary = update::fetch(&agent.client, &update::Keys::of_the_project()).await?;
    let _no_write = agent.no_write_under_way().await?;
    // The download can take minutes.
    if any_game_runs(agent, playing) {
        not_updated(agent).await;
        return Ok(());
    }
    let version = update::replace(&exe, &binary).await?;
    tracing::info!("updated to {version}, restarting");
    Err(update::restart(&exe))
}

pub(super) async fn back_up_now(agent: &Agent, game: &str) -> anyhow::Result<()> {
    let _working = agent.lock_game(game, Mode::Manual).await?;
    agent.snapshot(game, Trigger::Manual, None).await?;
    match agent.send_of(game).await.failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Works on what the server said, one after the other. Beside the connection, not in it: a load
/// can take minutes, and is not cut short when the connection ends.
pub(super) async fn work_on(
    agent: &Agent,
    mut messages: mpsc::UnboundedReceiver<ServerMessage>,
    playing: &Playing,
    look: &Notify,
) {
    while let Some(message) = messages.recv().await {
        on_message(agent, message, playing, look).await;
    }
}
