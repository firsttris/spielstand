//! The live connection of a PC: what it plays, and what the server tells it at once.

use axum::{
    extract::{
        State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::Response,
};
use chrono::Utc;
use futures::{SinkExt, StreamExt, stream::SplitSink};
use spielstand_protocol::{AgentMessage, ServerMessage};
use tokio::time::Instant;

use crate::{app::AppState, auth::Agent, db, modes, presence};

pub async fn ws(State(state): State<AppState>, agent: Agent, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| live(state, agent, socket))
}

async fn is_paired(state: &AppState, device: &str) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM devices WHERE id = ? AND removed_at IS NULL")
        .bind(device)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.is_some())
}

/// Whether the PC took the message. One stuck on the way, as nobody reads at the other end, waits
/// only as long as there are signs of life.
async fn send(
    state: &AppState,
    device: &str,
    tx: &mut SplitSink<WebSocket, Message>,
    message: &ServerMessage,
    heard: Instant,
) -> bool {
    let Ok(text) = serde_json::to_string(message) else {
        return true;
    };
    let mut sending = tx.send(Message::Text(text.into()));
    let mut left = state.settings.silence;
    while !left.is_zero() {
        match tokio::time::timeout(left, &mut sending).await {
            Ok(sent) => return sent.is_ok(),
            Err(_) => left = presence::time_left(state, device, heard.into_std()).await,
        }
    }
    false
}

async fn live(state: AppState, agent: Agent, socket: WebSocket) {
    let (conn, mut outgoing) = state.hub.connect(&agent.device_id);
    // Removed between its request and now, there was no connection to end yet.
    if !is_paired(&state, &agent.device_id).await.unwrap_or(false) {
        state.hub.disconnect(&agent.device_id, conn);
        return;
    }
    let (mut tx, mut rx) = socket.split();
    let mut heard = Instant::now();
    if let Ok(settings) = modes::agent_settings(&state, &agent.device_id).await
        && !send(
            &state,
            &agent.device_id,
            &mut tx,
            &ServerMessage::Settings { settings },
            heard,
        )
        .await
    {
        state.hub.disconnect(&agent.device_id, conn);
        return;
    }
    let mut deadline = Instant::now() + state.settings.silence;
    loop {
        tokio::select! {
            () = tokio::time::sleep_until(deadline) => {
                // Too busy to ping, it may still send requests.
                let left = presence::time_left(&state, &agent.device_id, heard.into_std()).await;
                if left.is_zero() { break; }
                deadline = Instant::now() + left;
            }
            message = outgoing.recv() => {
                // `None`: the device was removed.
                let Some(message) = message else { break };
                if !send(&state, &agent.device_id, &mut tx, &message, heard).await { break; }
            }
            incoming = rx.next() => {
                let Some(Ok(message)) = incoming else { break };
                heard = Instant::now();
                deadline = Instant::now() + state.settings.silence;
                let Message::Text(text) = message else { continue };
                let Ok(parsed) = serde_json::from_str::<AgentMessage>(&text) else { continue };
                if let Some(reply) = handle(&state, &agent, parsed).await
                    && !send(&state, &agent.device_id, &mut tx, &reply, heard).await
                {
                    break;
                }
            }
        }
    }
    state.hub.disconnect(&agent.device_id, conn);
    let _ = presence::saw(&state, &agent.device_id, Utc::now() - heard.elapsed()).await;
}

async fn handle(state: &AppState, agent: &Agent, message: AgentMessage) -> Option<ServerMessage> {
    let result = match message {
        AgentMessage::Ping => return Some(ServerMessage::Pong),
        AgentMessage::Hello { agent_version } => {
            sqlx::query("UPDATE devices SET agent_version = ?, last_seen = ? WHERE id = ?")
                .bind(agent_version)
                .bind(db::now())
                .bind(&agent.device_id)
                .execute(&state.db)
                .await
                .map(|_| ())
                .map_err(anyhow::Error::from)
        }
        AgentMessage::Playing { game } => presence::set_playing(state, &agent.device_id, Some(&game)).await,
        AgentMessage::Stopped { .. } => presence::set_playing(state, &agent.device_id, None).await,
    };
    if let Err(e) = result {
        tracing::warn!("live message from {}: {e:#}", agent.name);
    }
    None
}
