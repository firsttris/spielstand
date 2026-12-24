//! The background service: live connection to the server, outbox, running games, watched save
//! folders, catch-up and the reports for the web UI.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use spielstand_protocol::{ServerMessage, Trigger};
use tokio::sync::{Notify, mpsc};

use crate::{
    agent::Agent,
    config::Dirs,
    connection::{self, Rhythm},
    disk,
    emulators::{self, open::OpenTitles},
    ending::{Ending, played_now},
    gate::{self, Refusal},
    lang::pick,
    running::{self, Watcher},
    say,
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

async fn on_message(agent: &Agent, message: ServerMessage, playing: &Playing, look: &Notify) {
    let result = match message {
        ServerMessage::NewHead { game, .. } if !busy(agent, &game, playing) => {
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
        ServerMessage::Update => update(agent, playing).await,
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

async fn not_updated(agent: &Agent) {
    agent
        .ui
        .info(
            pick(
                "Spielstand-Agent nicht aktualisiert",
                "Spielstand agent not updated",
            ),
            pick(
                "Gerade läuft ein Spiel. Beende es und versuche es erneut.",
                "A game is running. Quit it and try again.",
            ),
        )
        .await;
}

/// Never while a game runs: its saves are backed up when it ends, by this agent. Nor while a save
/// is being written: the new program takes this one's place at once.
async fn update(agent: &Agent, playing: &Playing) -> anyhow::Result<()> {
    if any_game_runs(agent, playing) {
        not_updated(agent).await;
        return Ok(());
    }
    let exe = update::current_exe()?;
    let binary = agent.client.agent_binary().await?;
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

async fn back_up_now(agent: &Agent, game: &str) -> anyhow::Result<()> {
    let _working = agent.lock_game(game, Mode::Manual).await?;
    agent.snapshot(game, Trigger::Manual, None).await?;
    match agent.send_of(game).await.failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Works on what the server said, one after the other. Beside the connection, not in it: a load
/// can take minutes, and is not cut short when the connection ends.
async fn work_on(
    agent: &Agent,
    mut messages: mpsc::UnboundedReceiver<ServerMessage>,
    playing: &Playing,
    look: &Notify,
) {
    while let Some(message) = messages.recv().await {
        on_message(agent, message, playing, look).await;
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

/// The share of the time a catch-up works, so that it is not felt: it rests four times as long.
const CATCH_UP_REST: u32 = 4;
/// A server that answers slowly must not make it rest for minutes.
const LONGEST_REST: Duration = Duration::from_secs(2);

/// Sends the outbox; only one at a time, or a slow line carries the same package twice.
async fn flush(agent: &Agent, sending: &tokio::sync::Mutex<()>) {
    let _alone = sending.lock().await;
    let _ = agent.flush().await;
}

/// Syncs every game to follow that is not running; uploads changes, fetches new heads.
async fn catch_up(agent: &Agent, playing: &Playing) {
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
async fn discover(agent: &Agent, playing: &Playing) {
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

/// Looks for games with saves this agent does not know: when that is due, and when `look` says so
/// (new settings). Alone in its task, as looking through the manifest waits while a game runs.
async fn keep_looking(agent: &Agent, playing: &Playing, timings: &Timings, look: &Notify) {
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
                    agent.configure_scanner();
                }
                due
            }
        };
    }
}

/// How often the install folders are read again (a game installed since).
const INSTALLS_EVERY: Duration = Duration::from_secs(600);

async fn watch_processes(agent: &Agent, playing: &Playing, every: Duration) {
    let mut watcher = Watcher::default();
    let mut installs = vec![];
    let mut installs_at = Instant::now() - INSTALLS_EVERY;
    let mut reading: Option<tokio::task::JoinHandle<Vec<(String, PathBuf)>>> = None;
    let mut open_titles = OpenTitles::default();
    let mut ending = Ending::default();
    loop {
        ending.forget_done(playing);
        // Read beside the polling, not awaited: the launcher scan runs where the full scan
        // runs, which waits while a game runs, and only this loop says when that ends.
        if reading.is_none() && installs_at.elapsed() > INSTALLS_EVERY {
            let a = agent.clone();
            reading = Some(tokio::task::spawn_blocking(move || a.read_installs()));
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
            for game in open_titles.of(pid, Instant::now(), || agent.scanner.emulator_games()) {
                now_running.entry(game.clone()).or_insert(pid);
            }
        }
        // Looking through the whole manifest waits while a game runs.
        agent
            .scanner
            .pause(!now_running.is_empty() || !wrapped.is_empty());
        for game in now_running.keys() {
            if playing.lock().unwrap().contains_key(game) {
                continue;
            }
            playing.lock().unwrap().insert(game.clone(), Instant::now());
            tracing::info!("{game} started");
            if emulators::title_id(game).is_none() {
                let _ = agent.client.presence(Some(game)).await;
                // Started without the launch option: say what it is played on top of.
                let (a, g) = (agent.clone(), game.clone());
                tokio::spawn(async move { a.game_started(&g).await });
            }
        }
        let ended: Vec<(String, Instant)> = playing
            .lock()
            .unwrap()
            .iter()
            .filter(|(g, _)| !now_running.contains_key(*g) && !ending.contains(g))
            .map(|(g, started)| (g.clone(), *started))
            .collect();
        for (game, started) in ended {
            tracing::info!("{game} ended");
            ending.begin(agent, playing, game, started);
        }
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
