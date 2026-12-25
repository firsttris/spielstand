//! What the service keeps an eye on: running games and the folders with saves.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::{
    agent::Agent,
    disk,
    emulators::{self, open::OpenTitles},
    ending::Ending,
    file_names::FileNames,
    running::{self, Watcher},
    watch::{self, Debounce},
};

use super::{Playing, Timings, report};

/// How often the install folders are read again (a game installed since).
pub(super) const INSTALLS_EVERY: Duration = Duration::from_secs(600);

pub(super) async fn watch_processes(agent: &Agent, playing: &Playing, every: Duration) {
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
pub(super) async fn watched_folders(agent: &Agent) -> Vec<(PathBuf, String)> {
    let games = agent.games_here().await;
    let names = agent.store.all_file_names().await.unwrap_or_default();
    let agent = agent.clone();
    tokio::task::spawn_blocking(move || {
        let unnamed = FileNames::default();
        let _pass = crate::engine::ScanPass::new(agent.scanner.clone());
        games
            .into_iter()
            .flat_map(|g| {
                let files: Vec<PathBuf> =
                    disk::find(agent.scanner.as_ref(), &g, names.get(&g).unwrap_or(&unnamed))
                        .sources
                        .into_iter()
                        // A folder is watched under one path, though several links may lead to it.
                        .map(|s| disk::real_path(&s.path))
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
pub(super) async fn watch_saves(agent: &Agent, timings: &Timings) {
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
                        for game in watch::games_for(&path, &folders) {
                            debounce.touch(game, Instant::now());
                        }
                    }
                    watch::Change::Removed(path) => {
                        watch::removed(&mut watched, &path);
                        for game in watch::games_for(&path, &folders) {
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
