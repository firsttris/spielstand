//! The gate every write to a save goes through, whoever asks for it (the service, a game that
//! is about to start, the command line). A version is written only
//!
//! - by the one flow that holds the game's lock, across all processes of the agent
//!   ([`Agent::lock_game`]),
//! - while the game does not run, looked at right before the files are swapped in
//!   ([`Agent::turn_to_write`]),
//! - over a state that is a version, and that is still the one on the disk (`restore`),
//!
//! and a newer state is loaded on its own only after the server was asked for the heads
//! just now, and never over a state that still waits for its upload (`sync`, `core::plan`).

use std::{fmt, time::Duration};

use crate::{
    agent::{Agent, InstallDirs},
    emulators,
    locks::{self, Held},
    running::{self, Watcher},
    sync::Mode,
};

/// Why nothing was written, although nothing is wrong: it goes through at another time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The game runs on this PC.
    GameRuns,
    /// Another process of the agent works on the game.
    Busy,
    /// The saves changed since they were backed up.
    Changed,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::GameRuns => "the game is running; nothing was loaded",
            Self::Busy => "another process of the agent works on this game",
            Self::Changed => "the save files changed since they were backed up; nothing was loaded",
        })
    }
}

impl std::error::Error for Refusal {}

/// The refusal an error stands for, if it is one.
pub fn refusal(e: &anyhow::Error) -> Option<Refusal> {
    e.downcast_ref::<Refusal>().copied()
}

/// How long the start of a game waits for another process that works on its saves; then it
/// starts with the state on the disk.
pub const LAUNCH_WAIT: Duration = Duration::from_secs(20);

/// How long any other flow waits, besides the time a question to the person may take: longer than
/// a request usually takes, but a stopped process must not stop the others for good.
const FLOW_WAIT: Duration = Duration::from_secs(120);

/// Held while a flow works on one game (first the file, then the flow's lock, let go in this
/// order).
pub(crate) struct Working {
    _between_processes: Held,
    _between_flows: tokio::sync::OwnedMutexGuard<()>,
}

impl Agent {
    /// Held while a flow reads and writes one game's disk and base. The file watcher, the
    /// server's pushes and the catch-up run side by side, the launch wrapper and the command
    /// line in processes of their own; interleaved on one game, a flow can decide on heads
    /// fetched before another one recorded a change, and fast-forward over it.
    ///
    /// Whoever gets it first after a crash settles what a load left behind, so no flow ever takes
    /// a mixture of two versions for a state of its own.
    pub(crate) async fn lock_game(&self, game: &str, mode: Mode) -> anyhow::Result<Working> {
        let flow = self
            .games_in_work
            .lock()
            .unwrap()
            .entry(game.to_string())
            .or_default()
            .clone();
        let patience = match mode {
            Mode::Launch => self.launch_wait,
            _ => FLOW_WAIT + Duration::from_secs(self.config.question_seconds),
        };
        let between_flows = flow.lock_owned().await;
        let working = Working {
            _between_processes: locks::work(&self.dirs, game, patience).await?,
            _between_flows: between_flows,
        };
        self.settle(game, mode).await?;
        Ok(working)
    }

    /// The games' install folders, read again now.
    pub(crate) fn read_installs(&self) -> InstallDirs {
        let read = self.install_dirs();
        *self.installs.lock().unwrap() = Some(read.clone());
        read
    }

    /// The install folders as read last (the service reads them every few minutes). The first
    /// time this takes seconds.
    pub(crate) fn installs(&self) -> InstallDirs {
        let known = self.installs.lock().unwrap().clone();
        known.unwrap_or_else(|| self.read_installs())
    }

    /// Whether `game` runs here now: started through the launch option, found among the
    /// processes, or a Switch game while an emulator runs (which title it plays is not visible).
    /// Looks at the processes afresh, so it blocks for a moment.
    pub fn is_running(&self, game: &str) -> bool {
        running::wrapped(&self.dirs)
            .iter()
            .any(|g| self.is_same_game(g, game))
            || self.has_process(game)
            || emulator_runs_for(game)
    }

    fn has_process(&self, game: &str) -> bool {
        let folders = self.folders_of(game);
        !folders.is_empty() && !Watcher::default().running(&folders).is_empty()
    }

    fn folders_of(&self, game: &str) -> InstallDirs {
        let installs = self.installs().into_iter();
        installs.filter(|(g, _)| self.is_same_game(g, game)).collect()
    }

    /// The game was started without the launch option and runs still.
    fn runs_unwrapped(&self, game: &str) -> bool {
        let folders = self.folders_of(game);
        !folders.is_empty() && running::runs_unwrapped(&folders)
    }

    /// [`Agent::is_running`] for a flow in `mode`. The wrapper that is about to start the game does
    /// not count itself, nor what started it: their command lines name the game's folder too.
    fn runs_for(&self, game: &str, mode: Mode) -> bool {
        match mode {
            Mode::Launch => {
                running::wrapped_by_others(&self.dirs)
                    .iter()
                    .any(|g| self.is_same_game(g, game))
                    || self.runs_unwrapped(game)
                    || emulator_runs_for(game)
            }
            Mode::Manual | Mode::Background => self.is_running(game),
        }
    }

    /// Refuses when the game runs: asked before the work of a load is done for nothing.
    pub(crate) async fn check_not_running(&self, game: &str, mode: Mode) -> anyhow::Result<()> {
        let (agent, g) = (self.clone(), game.to_string());
        let runs = move || {
            // The game may have been installed since the service last read them.
            agent.read_installs();
            agent.runs_for(&g, mode)
        };
        match tokio::task::spawn_blocking(runs).await? {
            true => Err(Refusal::GameRuns.into()),
            false => Ok(()),
        }
    }

    /// The turn to change `game`'s files: while it is held no wrapper starts the game, and it
    /// did not run when the turn began.
    pub(crate) fn turn_to_write(&self, game: &str, mode: Mode) -> anyhow::Result<Held> {
        let turn = locks::write_turn(&self.dirs, game, locks::WRITE_WAIT)?;
        if self.runs_for(game, mode) {
            return Err(Refusal::GameRuns.into());
        }
        Ok(turn)
    }
}

fn emulator_runs_for(game: &str) -> bool {
    if emulators::title_id(game).is_none() {
        return false;
    }
    let mut watcher = Watcher::default();
    watcher.running(&[]);
    watcher.program(emulators::PROCESSES).is_some()
}
