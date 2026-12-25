//! The background service: live connection to the server, outbox, running games, watched save
//! folders, catch-up and the reports for the web UI.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use spielstand_protocol::ServerMessage;
use tokio::sync::{Notify, mpsc};

use crate::{
    agent::Agent,
    connection::{self, Rhythm},
    ending::played_now,
    running, tray,
};

mod catch_up;
mod messages;
mod watching;
use catch_up::{catch_up, flush, keep_looking};
use messages::work_on;
use watching::{watch_processes, watch_saves};

/// How often the service does what; shorter in tests.
#[derive(Clone, Debug)]
pub struct Timings {
    pub catch_up: Duration,
    pub full_scan: Duration,
    pub process_poll: Duration,
    /// How long a game's save files must be quiet before the new state is recorded.
    pub quiet: Duration,
    /// How often the watched folders are worked out again (games installed, saves moved).
    pub rewatch: Duration,
    pub reconnect_min: Duration,
    pub reconnect_max: Duration,
    /// How the live connection is kept.
    pub connection: Rhythm,
}

impl Timings {
    /// The defaults; `SPIELSTAND_QUIET_SECONDS` sets how long save files must be quiet before
    /// a change is backed up.
    pub fn from_env() -> Self {
        let mut timings = Self::default();
        if let Some(seconds) = std::env::var("SPIELSTAND_QUIET_SECONDS")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|s| *s > 0.0)
        {
            timings.quiet = Duration::from_secs_f64(seconds);
        }
        timings
    }
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            catch_up: Duration::from_secs(30 * 60),
            full_scan: Duration::from_secs(6 * 3600),
            process_poll: Duration::from_secs(5),
            quiet: Duration::from_secs(10),
            rewatch: Duration::from_secs(10 * 60),
            reconnect_min: Duration::from_secs(5),
            reconnect_max: Duration::from_secs(60),
            connection: Rhythm {
                ping: Duration::from_secs(30),
                silence: Duration::from_secs(75),
            },
        }
    }
}

/// The games the process watcher sees running, since when. Everyone asks the live state, not a
/// copy from before a long pass; locked only for a moment, never across an await.
pub(crate) type Playing = Arc<Mutex<BTreeMap<String, Instant>>>;

/// Whether `game` is left alone for now. What keeps saves from being written into a running game
/// is the look right before a write (see `gate`); this saves the work of getting there.
fn busy(agent: &Agent, game: &str, playing: &Playing) -> bool {
    playing.lock().unwrap().contains_key(game) || running::wrapped(&agent.dirs).iter().any(|g| g == game)
}

fn any_game_runs(agent: &Agent, playing: &Playing) -> bool {
    !playing.lock().unwrap().is_empty() || !running::wrapped(&agent.dirs).is_empty()
}

async fn report(agent: &Agent) {
    if let Err(e) = agent.report().await {
        tracing::warn!("report: {e:#}");
    }
}

/// One live connection; returns when it ended. `Err`: there was none.
async fn connect(
    agent: &Agent,
    playing: &Playing,
    rhythm: Rhythm,
    messages: &mpsc::UnboundedSender<ServerMessage>,
    connected: &Notify,
) -> anyhow::Result<()> {
    let line = connection::open(&agent.client, played_now(agent, playing), rhythm).await?;
    tracing::info!("connected to {}", agent.client.server());
    agent.status.update(|s| s.connected = true);
    connected.notify_one();
    if let Err(e) = connection::listen(line, messages, rhythm).await {
        tracing::warn!("live connection: {e:#}");
    }
    Ok(())
}

pub async fn run(agent: Agent) -> anyhow::Result<()> {
    run_with(agent, Timings::from_env()).await
}

pub async fn run_with(agent: Agent, timings: Timings) -> anyhow::Result<()> {
    let playing: Playing = Arc::default();
    // The service's tasks end with it: dropped, it leaves no save watcher behind
    let mut tasks = tokio::task::JoinSet::new();
    agent.refresh_settings().await;
    let (look, sync_now) = (Arc::new(Notify::new()), tray::spawn(&agent));

    // Looking through the disk takes minutes with many games; neither the live connection (and with
    // it "online" and the agent's version in the web UI) nor the save watcher waits for it. A
    // game it finds makes the watcher work out its folders again (`places_changed`).
    let (a, p, t, l) = (agent.clone(), playing.clone(), timings.clone(), look.clone());
    tasks.spawn(async move {
        a.settle_all().await;
        keep_looking(&a, &p, &t, &l).await;
    });

    let (a, t) = (agent.clone(), timings.clone());
    tasks.spawn(async move {
        report(&a).await;
        watch_saves(&a, &t).await;
    });

    let (a, p, every) = (agent.clone(), playing.clone(), timings.process_poll);
    tasks.spawn(async move { watch_processes(&a, &p, every).await });

    let sending = Arc::new(tokio::sync::Mutex::new(()));
    let (a, p, t, sends) = (agent.clone(), playing.clone(), timings.clone(), sending.clone());
    tasks.spawn(async move {
        loop {
            if let Err(e) = a.tidy().await {
                tracing::warn!("removing old files: {e:#}");
            }
            tokio::time::sleep(t.catch_up).await;
            flush(&a, &sends).await;
            catch_up(&a, &p).await;
            report(&a).await;
        }
    });

    // The tray's "sync now", and every new connection: the catch-up, which leaves running games
    // alone
    let (a, p, s, sends) = (agent.clone(), playing.clone(), sync_now.clone(), sending.clone());
    tasks.spawn(async move {
        loop {
            s.notified().await;
            flush(&a, &sends).await;
            catch_up(&a, &p).await;
            report(&a).await;
        }
    });

    // Without a live connection, also where a proxy lets none through. Not awaited where the
    // connection is made: an upload can take hours.
    let send_now = Arc::new(Notify::new());
    let (a, s) = (agent.clone(), send_now.clone());
    tasks.spawn(async move {
        loop {
            s.notified().await;
            flush(&a, &sending).await;
        }
    });

    let (messages, said) = mpsc::unbounded_channel();
    let (a, p, l) = (agent.clone(), playing.clone(), look.clone());
    tasks.spawn(async move { work_on(&a, said, &p, &l).await });

    let mut backoff = timings.reconnect_min;
    loop {
        match connect(&agent, &playing, timings.connection, &messages, &sync_now).await {
            Ok(()) => backoff = timings.reconnect_min,
            Err(e) => tracing::warn!("no live connection: {e:#}"),
        }
        agent.status.update(|s| s.connected = false);
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(timings.reconnect_max);
        send_now.notify_one();
    }
}
