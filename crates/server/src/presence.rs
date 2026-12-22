//! Who is playing what. A report counts while the agent is connected, or for a few minutes
//! after the connection dropped (a sleeping laptop must not look idle at once). A connection
//! nothing comes through for as long is gone, even if nobody closed it.

use spielstand_protocol::EventKind;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use axum::body::{Body, Bytes};
use chrono::{DateTime, Utc};
use futures::{Stream, StreamExt};

use crate::{app::AppState, db};

/// Agents ping every 30 seconds, but not while they catch up or load a version: then only their
/// requests tell that they are there, and one large package may take a while.
pub const STALE_AFTER: Duration = Duration::from_secs(5 * 60);

/// Not every request of an agent needs a write: a minute apart is enough for [`STALE_AFTER`].
pub fn note_every(state: &AppState) -> Duration {
    state.settings.silence / 5
}

/// `device` started `game`, or stopped. If it was gone before, the session noted last may have
/// ended unseen (a flat battery, no network): then the same game is a new session.
pub async fn started_or_stopped(state: &AppState, device: &str, game: Option<&str>) -> anyhow::Result<()> {
    if game.is_some() && state.hub.take_return(device) {
        sqlx::query("UPDATE devices SET playing_game = NULL, playing_since = NULL WHERE id = ?")
            .bind(device)
            .execute(&state.db)
            .await?;
    }
    set_playing(state, device, game).await
}

/// `device` plays `game`, or nothing. Agents say it again whenever they connect: only a change
/// starts the time anew and goes into the activity.
pub async fn set_playing(state: &AppState, device: &str, game: Option<&str>) -> anyhow::Result<()> {
    let done = sqlx::query(
        "UPDATE devices SET playing_game = ?1, playing_since = ?2 WHERE id = ?3 AND playing_game IS NOT ?1",
    )
    .bind(game)
    .bind(game.map(|_| db::now()))
    .bind(device)
    .execute(&state.db)
    .await?;
    saw(state, device, Utc::now()).await?;
    if done.rows_affected() == 0 {
        return Ok(());
    }
    let text = match game {
        Some(_) => EventKind::Started,
        None => EventKind::Stopped,
    };
    db::event(&state.db, Some(device), game, text).await
}

/// The device gave a sign of life at `at`. A time ahead of the clock is from before the clock was
/// set right and says nothing.
pub async fn saw(state: &AppState, device: &str, at: DateTime<Utc>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE devices SET last_seen = CASE WHEN last_seen > ?1 AND last_seen <= ?2 THEN last_seen ELSE ?1 END
         WHERE id = ?3",
    )
        .bind(db::ts(at))
        .bind(db::now())
        .bind(device)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// How long nothing came from the device for sure, by its requests and what was noted with
/// [`saw`]. A request may have come up to [`note_every`] after the last one noted.
pub async fn silence(state: &AppState, device: &str) -> anyhow::Result<Duration> {
    let (seen,): (Option<String>,) = sqlx::query_as("SELECT last_seen FROM devices WHERE id = ?")
        .bind(device)
        .fetch_one(&state.db)
        .await?;
    Ok(seen.map_or(Duration::MAX, |seen| {
        silent_for(&seen).saturating_sub(note_every(state))
    }))
}

/// How long the live connection may still wait for a sign of life, the last one over it at `heard`.
pub async fn time_left(state: &AppState, device: &str, heard: Instant) -> Duration {
    let _ = saw(state, device, Utc::now() - heard.elapsed()).await;
    let silence = silence(state, device).await.unwrap_or_default();
    state.settings.silence.saturating_sub(silence)
}

/// The body of an upload or a download of `device`: every piece that passes is a sign of life, for
/// one large package can take longer than [`STALE_AFTER`].
pub fn signs_of_life(
    state: &AppState,
    device: &str,
    body: Body,
) -> impl Stream<Item = Result<Bytes, axum::Error>> + use<> {
    let (state, device) = (state.clone(), device.to_string());
    let mut noted = Instant::now();
    body.into_data_stream().then(move |piece| {
        let due = piece.is_ok() && noted.elapsed() >= note_every(&state);
        if due {
            noted = Instant::now();
        }
        let (state, device) = (state.clone(), device.clone());
        async move {
            if due {
                let _ = saw(&state, &device, Utc::now()).await;
            }
            piece
        }
    })
}

/// Whether `device` plays `game` right now.
pub async fn plays(state: &AppState, device: &str, game: &str) -> anyhow::Result<bool> {
    let row: Option<(Option<String>,)> =
        sqlx::query_as("SELECT last_seen FROM devices WHERE id = ? AND playing_game = ?")
            .bind(device)
            .bind(game)
            .fetch_optional(&state.db)
            .await?;
    Ok(row.is_some_and(|(seen,)| is_current(state, device, seen.as_deref())))
}

/// How long ago `seen` was; not at all if the clock went back.
fn silent_for(seen: &str) -> Duration {
    (Utc::now() - db::parse(seen)).to_std().unwrap_or_default()
}

pub fn is_current(state: &AppState, device: &str, last_seen: Option<&str>) -> bool {
    state.hub.is_online(device) || last_seen.is_some_and(|s| silent_for(s) < STALE_AFTER)
}

/// Games played right now on devices other than `device`, with the device name.
pub async fn playing_elsewhere(state: &AppState, device: &str) -> anyhow::Result<BTreeMap<String, String>> {
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, name, playing_game, last_seen FROM devices
         WHERE playing_game IS NOT NULL AND id != ? AND removed_at IS NULL",
    )
    .bind(device)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|(id, _, _, seen)| is_current(state, id, seen.as_deref()))
        .map(|(_, name, game, _)| (game, name))
        .collect())
}
