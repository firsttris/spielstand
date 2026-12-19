//! The background service: live connection to the server, outbox, running games, watched save
//! folders, catch-up and the reports for the web UI.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{SinkExt, StreamExt};
use spielstand_protocol::{AgentMessage, ServerMessage, Trigger, paths};
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

use crate::{
    agent::Agent,
    config::Dirs,
    disk, emulators,
    running::{self, Watcher},
    sync::{Mode, Outcome},
    tray, update,
    watch::{self, Debounce},
};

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
        }
    }
}

type Playing = Arc<Mutex<BTreeMap<String, (u32, Instant)>>>;

fn busy(agent: &Agent, game: &str, playing: &BTreeMap<String, (u32, Instant)>) -> bool {
    playing.contains_key(game) || running::wrapped(&agent.dirs).iter().any(|g| g == game)
}

async fn report(agent: &Agent) {
    if let Err(e) = agent.report().await {
        tracing::warn!("report: {e:#}");
    }
}

async fn on_message(agent: &Agent, message: ServerMessage, playing: &BTreeMap<String, (u32, Instant)>) {
    let result = match message {
        ServerMessage::NewHead { game, .. } if !busy(agent, &game, playing) => {
            let result = agent.sync_game(&game, Mode::Background).await.map(|_| ());
            report(agent).await;
            result
        }
        ServerMessage::Restore { game, version } => {
            let result = if busy(agent, &game, playing) {
                agent
                    .ui
                    .info(
                        &format!("{game} läuft gerade"),
                        "Der Stand wurde nicht geladen. Beende das Spiel und versuche es erneut.",
                    )
                    .await;
                Ok(())
            } else {
                agent.restore_version(&game, &version).await
            };
            report(agent).await;
            result
        }
        ServerMessage::BackUp { game } => back_up_now(agent, &game).await,
        ServerMessage::Update => update(agent, playing).await,
        // The server sends the settings on every connection; only changed ones (game folders,
        // custom games, prefix choices) can reveal saves the last scan did not see.
        ServerMessage::Settings { settings } => {
            if agent.apply_settings(settings) {
                discover(agent, playing).await;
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

/// Never while a game runs: its saves are backed up when it ends, by this agent.
async fn update(agent: &Agent, playing: &BTreeMap<String, (u32, Instant)>) -> anyhow::Result<()> {
    if !playing.is_empty() || !running::wrapped(&agent.dirs).is_empty() {
        agent
            .ui
            .info(
                "Spielstand-Agent nicht aktualisiert",
                "Gerade läuft ein Spiel. Beende es und versuche es erneut.",
            )
            .await;
        return Ok(());
    }
    let exe = update::current_exe()?;
    let binary = agent.client.agent_binary().await?;
    let version = update::replace(&exe, &binary).await?;
    tracing::info!("updated to {version}, restarting");
    Err(update::restart(&exe))
}

async fn back_up_now(agent: &Agent, game: &str) -> anyhow::Result<()> {
    let _working = agent.lock_game(game).await;
    let scanner = agent.scanner.clone();
    disk::snapshot(
        &agent.dirs,
        &agent.store,
        scanner.as_ref(),
        &agent.config.device_id,
        game,
        Trigger::Manual,
        None,
    )
    .await?;
    agent.flush().await?;
    Ok(())
}

fn ws_url(server: &str) -> String {
    let base = server
        .replacen("https://", "wss://", 1)
        .replacen("http://", "ws://", 1);
    format!("{base}{}", paths::WS)
}

/// One live connection; returns when it drops.
async fn connect(agent: &Agent, playing: &Playing) -> anyhow::Result<()> {
    let mut req = ws_url(agent.client.server()).into_client_request()?;
    req.headers_mut().insert(
        "authorization",
        format!("Bearer {}", agent.client.token()).parse()?,
    );
    let (ws, _) = tokio_tungstenite::connect_async(req).await?;
    let (mut tx, mut rx) = ws.split();
    let hello = AgentMessage::Hello {
        agent_version: env!("CARGO_PKG_VERSION").into(),
    };
    tx.send(Message::Text(serde_json::to_string(&hello)?.into()))
        .await?;
    tracing::info!("connected to {}", agent.client.server());
    agent.status.update(|s| s.connected = true);
    let _ = agent.flush().await;
    catch_up(agent, &playing.lock().await.clone()).await;
    report(agent).await;
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            _ = ping.tick() => tx.send(Message::Text(serde_json::to_string(&AgentMessage::Ping)?.into())).await?,
            incoming = rx.next() => {
                let Some(message) = incoming else { return Ok(()) };
                if let Message::Text(text) = message?
                    && let Ok(parsed) = serde_json::from_str::<ServerMessage>(&text)
                {
                    let snapshot = playing.lock().await.clone();
                    on_message(agent, parsed, &snapshot).await;
                }
            }
        }
    }
}

/// The share of the time a catch-up works, so that it is not felt: it rests four times as long.
const CATCH_UP_REST: u32 = 4;
/// A server that answers slowly must not make it rest for minutes.
const LONGEST_REST: Duration = Duration::from_secs(2);

/// Syncs every game to follow that is not running; uploads changes, fetches new heads.
async fn catch_up(agent: &Agent, playing: &BTreeMap<String, (u32, Instant)>) {
    let games = agent.games_to_follow().await;
    let pass = agent.pass();
    for game in games.iter().filter(|g| !busy(agent, g, playing)) {
        let started = Instant::now();
        match agent.sync_in(game, Mode::Background, Some(&pass)).await {
            Ok(Outcome::Offline) => return,
            Ok(_) => {}
            Err(e) => tracing::warn!("{game}: {e:#}"),
        }
        tokio::time::sleep((started.elapsed() * CATCH_UP_REST).min(LONGEST_REST)).await;
    }
}

/// Looking through the whole manifest takes minutes of CPU; a restart (an update, a reboot) does
/// not need it again when the last one is recent. Remembered as the time of a marker file.
fn full_scan_due(dirs: &Dirs, every: Duration) -> bool {
    std::fs::metadata(dirs.last_full_scan())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok())
        .is_none_or(|since| since >= every)
}

fn full_scan_done(dirs: &Dirs) {
    if let Err(e) = std::fs::write(dirs.last_full_scan(), b"") {
        tracing::warn!("remembering the full scan: {e:#}");
    }
}

/// Games with saves this agent does not know yet.
async fn discover(agent: &Agent, playing: &BTreeMap<String, (u32, Instant)>) {
    let started = Instant::now();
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

/// How often the install folders are read again (a game installed since).
const INSTALLS_EVERY: Duration = Duration::from_secs(600);

async fn watch_processes(agent: &Agent, playing: &Playing, every: Duration) {
    let mut watcher = Watcher::default();
    let mut installs = vec![];
    let mut installs_at = Instant::now() - INSTALLS_EVERY;
    let mut reading: Option<tokio::task::JoinHandle<Vec<(String, PathBuf)>>> = None;
    loop {
        // Read beside the polling, not awaited: the launcher scan runs where the full scan
        // runs, which waits while a game runs, and only this loop says when that ends.
        if reading.is_none() && installs_at.elapsed() > INSTALLS_EVERY {
            let a = agent.clone();
            reading = Some(tokio::task::spawn_blocking(move || a.install_dirs()));
            installs_at = Instant::now();
        }
        if let Some(done) = reading.take_if(|r| r.is_finished()) {
            installs = done.await.unwrap_or_default();
        }
        let wrapped = running::wrapped(&agent.dirs);
        let mut now_running: BTreeMap<String, u32> = watcher
            .running(&installs)
            .into_iter()
            .filter(|(g, _)| !wrapped.contains(g))
            .collect();
        // Which title an emulator plays is not visible from outside: while one runs, every
        // Switch game here counts as open, so none is written to.
        if let Some(pid) = watcher.program(emulators::PROCESSES) {
            for game in agent.scanner.emulator_games() {
                now_running.entry(game).or_insert(pid);
            }
        }
        // Looking through the whole manifest waits while a game runs.
        agent
            .scanner
            .pause(!now_running.is_empty() || !wrapped.is_empty());
        let mut state = playing.lock().await;
        for (game, pid) in &now_running {
            if !state.contains_key(game) {
                tracing::info!("{game} started");
                if emulators::title_id(game).is_none() {
                    let _ = agent.client.presence(Some(game)).await;
                    // Started without the launch option: say what it is played on top of.
                    let (a, g) = (agent.clone(), game.clone());
                    tokio::spawn(async move { a.game_started(&g).await });
                }
                state.insert(game.clone(), (*pid, Instant::now()));
            }
        }
        let ended: Vec<(String, Instant)> = state
            .iter()
            .filter(|(g, _)| !now_running.contains_key(*g))
            .map(|(g, (_, t))| (g.clone(), *t))
            .collect();
        for (game, started) in ended {
            state.remove(&game);
            tracing::info!("{game} ended");
            if let Err(e) = agent.after_session(&game, started.elapsed().as_secs()).await {
                tracing::warn!("{game}: after session: {e:#}");
            }
            // A new state that arrived while the game was open was not loaded then; now it is.
            if let Err(e) = agent.sync_game(&game, Mode::Background).await {
                tracing::warn!("{game}: sync after session: {e:#}");
            }
        }
        drop(state);
        tokio::time::sleep(every).await;
    }
}

/// The folders to watch: where each game's saves are now, see [`watch::save_folders`]. Worked
/// out every 10 minutes, so the files are only found, not read.
async fn watched_folders(agent: &Agent) -> Vec<(PathBuf, String)> {
    let games = agent.games_here().await;
    let agent = agent.clone();
    tokio::task::spawn_blocking(move || {
        let _pass = crate::engine::ScanPass::new(agent.scanner.clone());
        games
            .into_iter()
            .flat_map(|g| {
                let files: Vec<PathBuf> = disk::find(agent.scanner.as_ref(), &g)
                    .sources
                    .into_iter()
                    .map(|s| s.path)
                    .collect();
                watch::save_folders(&files)
                    .into_iter()
                    .map(move |dir| (dir, g.clone()))
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Records a game's new state once its save files have been quiet; never writes.
///
/// One watcher for the whole run: every 10 minutes (and when saves appeared in a new place) the
/// folders are worked out again and only the difference is watched or left. Every game is looked
/// at once at the start; after that only on a change, when events were lost, or when one of its
/// folders is watched anew (a save written there before sent no event).
async fn watch_saves(agent: &Agent, timings: &Timings) {
    let (mut watcher, mut changes) = loop {
        match watch::watcher() {
            Ok(made) => break made,
            Err(e) => {
                tracing::warn!("watching saves: {e:#}");
                tokio::time::sleep(timings.rewatch).await;
            }
        }
    };
    let mut watched = watch::Watched::new();
    let mut debounce = Debounce::new(timings.quiet);
    loop {
        let folders = watched_folders(agent).await;
        let wanted: BTreeSet<PathBuf> = folders.iter().map(|(d, _)| d.clone()).collect();
        let anew = watch::rewatch(&mut watcher, &mut watched, &wanted);
        for (_, game) in folders.iter().filter(|(dir, _)| anew.contains(dir)) {
            debounce.touch(game, Instant::now());
        }
        let until = Instant::now() + timings.rewatch;
        while Instant::now() < until {
            let wait = debounce
                .next_in(Instant::now())
                .unwrap_or(timings.rewatch)
                .min(until.saturating_duration_since(Instant::now()));
            tokio::select! {
                _ = agent.places_changed.notified() => break,
                Some(change) = changes.recv() => match change {
                    watch::Change::At(path) => {
                        if let Some(game) = watch::game_for(&path, &folders) {
                            debounce.touch(game, Instant::now());
                        }
                    }
                    watch::Change::Removed(path) => {
                        watch::removed(&mut watched, &path);
                        if let Some(game) = watch::game_for(&path, &folders) {
                            debounce.touch(game, Instant::now());
                        }
                    }
                    watch::Change::Lost => {
                        for (_, game) in &folders {
                            debounce.touch(game, Instant::now());
                        }
                    }
                },
                _ = tokio::time::sleep(wait) => {
                    let due = debounce.due(Instant::now());
                    let pass = (!due.is_empty()).then(|| agent.pass());
                    for game in &due {
                        if let Err(e) = agent.observe_in(game, pass.as_ref()).await {
                            debounce.retry_if_unstable(game, &e, Instant::now());
                            tracing::warn!("{game}: {e:#}");
                        }
                    }
                    if !due.is_empty() {
                        report(agent).await;
                    }
                }
            }
        }
    }
}

pub async fn run(agent: Agent) -> anyhow::Result<()> {
    run_with(agent, Timings::from_env()).await
}

pub async fn run_with(agent: Agent, timings: Timings) -> anyhow::Result<()> {
    let playing: Playing = Arc::default();
    // The service's tasks end with it: dropped, it leaves no save watcher behind
    let mut tasks = tokio::task::JoinSet::new();
    agent.refresh_settings().await;
    // Looking through the disk takes minutes with many games; the live connection (and with it
    // "online" and the agent's version in the web UI) does not wait for it. The save watcher
    // follows the games that scan finds, so it starts after it.
    let (a, t) = (agent.clone(), timings.clone());
    tasks.spawn(async move {
        if full_scan_due(&a.dirs, t.full_scan) {
            discover(&a, &BTreeMap::new()).await;
            full_scan_done(&a.dirs);
        }
        report(&a).await;
        watch_saves(&a, &t).await;
    });

    let (a, p, every) = (agent.clone(), playing.clone(), timings.process_poll);
    tasks.spawn(async move { watch_processes(&a, &p, every).await });

    let (a, p, t) = (agent.clone(), playing.clone(), timings.clone());
    tasks.spawn(async move {
        loop {
            tokio::time::sleep(t.catch_up).await;
            let _ = a.flush().await;
            let snapshot = p.lock().await.clone();
            catch_up(&a, &snapshot).await;
            let played = !snapshot.is_empty() || !running::wrapped(&a.dirs).is_empty();
            if !played && full_scan_due(&a.dirs, t.full_scan) {
                a.configure_scanner();
                discover(&a, &snapshot).await;
                full_scan_done(&a.dirs);
            }
            report(&a).await;
        }
    });

    // The tray's "sync now": the catch-up, which leaves running games alone
    let sync_now = tray::spawn(&agent);
    let (a, p) = (agent.clone(), playing.clone());
    tasks.spawn(async move {
        loop {
            sync_now.notified().await;
            let _ = a.flush().await;
            // Not holding the lock while catching up: the process watcher needs it
            let snapshot = p.lock().await.clone();
            catch_up(&a, &snapshot).await;
            report(&a).await;
        }
    });

    let mut backoff = timings.reconnect_min;
    loop {
        match connect(&agent, &playing).await {
            Ok(()) => backoff = timings.reconnect_min,
            Err(e) => tracing::warn!("live connection: {e:#}"),
        }
        agent.status.update(|s| s.connected = false);
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(timings.reconnect_max);
        let _ = agent.flush().await;
    }
}
