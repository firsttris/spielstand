//! Going through the games: those known, and the whole manifest for new ones.

use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::{
    agent::Agent,
    config::Dirs,
    sync::{Mode, Outcome},
};

use super::{Playing, Timings, any_game_runs, busy, report};

/// The share of the time a catch-up works, so that it is not felt: it rests four times as long.
pub(super) const CATCH_UP_REST: u32 = 4;

/// A server that answers slowly must not make it rest for minutes.
pub(super) const LONGEST_REST: Duration = Duration::from_secs(2);

/// Sends the outbox; only one at a time, or a slow line carries the same package twice.
pub(super) async fn flush(agent: &Agent, sending: &tokio::sync::Mutex<()>) {
    let _alone = sending.lock().await;
    let _ = agent.flush().await;
}

/// Syncs every game to follow that is not running; uploads changes, fetches new heads.
pub(super) async fn catch_up(agent: &Agent, playing: &Playing) {
    agent.look_at_prefixes().await;
    let games = agent.games_to_follow().await;
    let pass = agent.pass();
    for game in games.iter().filter(|g| !busy(agent, g, playing)) {
        let started = Instant::now();
        match agent.sync_in(game, Mode::Background, Some(&pass)).await {
            // One answer that failed is not the server gone: the other games go on.
            Ok(Outcome::Offline) if agent.client.heads().await.is_err() => return,
            Ok(_) => {}
            Err(e) => tracing::warn!("{game}: {e:#}"),
        }
        tokio::time::sleep((started.elapsed() * CATCH_UP_REST).min(LONGEST_REST)).await;
    }
}

/// Looking through the whole manifest takes minutes of CPU; a restart (an update, a reboot) does
/// not need it again when the last one is recent. Remembered as the time of a marker file.
pub(super) fn full_scan_due(dirs: &Dirs, every: Duration) -> bool {
    std::fs::metadata(dirs.last_full_scan())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_none_or(|since| since >= every)
}

pub(super) fn full_scan_done(dirs: &Dirs) {
    if let Err(e) = std::fs::write(dirs.last_full_scan(), b"") {
        tracing::warn!("remembering the full scan: {e:#}");
    }
}

/// Games with saves this agent does not know yet.
pub(super) async fn discover(agent: &Agent, playing: &Playing) {
    let started = Instant::now();
    // A game found is new only if the server does not have it under an older name.
    let _ = agent.heads().await;
    let scanner = agent.scanner.clone();
    let Ok(found) = tokio::task::spawn_blocking(move || scanner.games_with_saves()).await else {
        return;
    };
    tracing::info!(
        "looked for games with saves: {} found in {} s",
        found.len(),
        started.elapsed().as_secs()
    );
    let known = agent.store.tracked_games().await.unwrap_or_default();
    let pass = agent.pass();
    for game in found
        .iter()
        .filter(|g| !known.contains(g) && !busy(agent, g, playing))
    {
        if let Err(e) = agent.sync_in(game, Mode::Background, Some(&pass)).await {
            tracing::warn!("{game}: {e:#}");
        }
    }
}

/// Looks for games with saves this agent does not know: when that is due, and when `look` says so
/// (new settings). Alone in its task, as looking through the manifest waits while a game runs.
pub(super) async fn keep_looking(agent: &Agent, playing: &Playing, timings: &Timings, look: &Notify) {
    let is_due = || full_scan_due(&agent.dirs, timings.full_scan);
    let mut now = is_due();
    loop {
        if now {
            discover(agent, playing).await;
            full_scan_done(&agent.dirs);
            report(agent).await;
        }
        now = tokio::select! {
            () = look.notified() => true,
            () = tokio::time::sleep(timings.catch_up) => {
                let due = !any_game_runs(agent, playing) && is_due();
                if due {
                    agent.look_at_prefixes().await;
                }
                due
            }
        };
    }
}
