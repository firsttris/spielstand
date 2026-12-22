//! Stopping between two writes: systemd, a shutdown, Ctrl-C and the update of the agent itself end
//! this process, and a save being written at that moment is written to the end first. (If it does
//! end halfway after all, `settle` puts it right.)

use std::time::Duration;

use tokio::{
    signal::unix::{SignalKind, signal},
    sync::OwnedRwLockWriteGuard,
};

use crate::agent::Agent;

/// How long a write may take before the process ends anyway: less than systemd's 90 seconds.
const LONGEST_WRITE: Duration = Duration::from_secs(60);

impl Agent {
    /// Waits until this process writes no save; while the guard lives it begins none.
    pub async fn no_write_under_way(&self) -> anyhow::Result<OwnedRwLockWriteGuard<()>> {
        tokio::time::timeout(LONGEST_WRITE, self.writes.clone().write_owned())
            .await
            .map_err(|_| anyhow::anyhow!("a save is still being written"))
    }
}

/// From now on SIGTERM and SIGINT end this process only between two writes, in the way they
/// would have anyway.
pub fn only_between_writes(agent: &Agent) -> anyhow::Result<()> {
    let mut term = signal(SignalKind::terminate())?;
    let mut int = signal(SignalKind::interrupt())?;
    let agent = agent.clone();
    tokio::spawn(async move {
        let which = tokio::select! {
            _ = term.recv() => libc::SIGTERM,
            _ = int.recv() => libc::SIGINT,
        };
        let _no_write = agent.no_write_under_way().await;
        // SAFETY: resetting a signal's action and raising it touch no memory.
        unsafe {
            libc::signal(which, libc::SIG_DFL);
            libc::raise(which);
        }
    });
    Ok(())
}
