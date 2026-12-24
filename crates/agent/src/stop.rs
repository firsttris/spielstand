//! Stopping between two writes: systemd, a shutdown, Ctrl-C and the update of the agent itself end
//! this process, and a save being written at that moment is written to the end first. (If it does
//! end halfway after all, `settle` puts it right.)

use std::time::Duration;

use tokio::sync::OwnedRwLockWriteGuard;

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

/// From now on SIGTERM and SIGINT (on Windows Ctrl-C, closing the console and signing out) end this process only between two writes, in the way they
/// would have anyway.
pub fn only_between_writes(agent: &Agent) -> anyhow::Result<()> {
    let stop = asked::listen()?;
    let agent = agent.clone();
    tokio::spawn(async move {
        let which = stop.await;
        let _no_write = agent.no_write_under_way().await;
        asked::end(which);
    });
    Ok(())
}

#[cfg(unix)]
mod asked {
    use tokio::signal::unix::{SignalKind, signal};

    pub fn listen() -> std::io::Result<impl Future<Output = i32>> {
        let mut term = signal(SignalKind::terminate())?;
        let mut int = signal(SignalKind::interrupt())?;
        Ok(async move {
            tokio::select! {
                _ = term.recv() => libc::SIGTERM,
                _ = int.recv() => libc::SIGINT,
            }
        })
    }

    pub fn end(signal: i32) {
        // SAFETY: resetting a signal's action and raising it touch no memory.
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
}

#[cfg(windows)]
mod asked {
    use tokio::signal::windows::{ctrl_c, ctrl_close, ctrl_logoff, ctrl_shutdown};

    /// What a program ended by Ctrl-C returns (`STATUS_CONTROL_C_EXIT`).
    const ENDED: i32 = 0xC000_013A_u32 as i32;

    pub fn listen() -> std::io::Result<impl Future<Output = i32>> {
        let (mut c, mut close) = (ctrl_c()?, ctrl_close()?);
        let (mut logoff, mut shutdown) = (ctrl_logoff()?, ctrl_shutdown()?);
        Ok(async move {
            tokio::select! {
                _ = c.recv() => {}
                _ = close.recv() => {}
                _ = logoff.recv() => {}
                _ = shutdown.recv() => {}
            }
            ENDED
        })
    }

    pub fn end(code: i32) {
        std::process::exit(code);
    }
}
