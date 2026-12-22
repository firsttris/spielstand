//! Locks between the agent's processes: the service, the launch wrapper of a running game and the
//! command line work on the same disk and the same database.
//!
//! They are `flock`s on files of the agent's data folder. The kernel lets go of them when the
//! process ends, however it ends, so a crash or a power cut leaves no lock behind, only an empty
//! file. Those files are never deleted: a process waiting on a deleted file would hold a lock
//! nobody else sees.
//!
//! Each game has two:
//! - **work** ([`Agent::lock_game`](crate::Agent)): held for a whole flow, over requests to the server and
//!   a question to the person.
//! - **write** ([`write_turn`]): held only while files are swapped in on the disk, a moment.
//!
//! The order is always the flow's lock inside the process, work, write. A game that starts takes
//! only the write lock, and only to wait for it (see `running::lock`): no circle is possible.

use std::{
    fs::File,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use spielstand_core::pack::sha256_hex;

use crate::{config::Dirs, gate::Refusal};

/// How often a lock another process holds is tried again.
const RETRY: Duration = Duration::from_millis(25);

/// How long a write waits for its turn, and a game that starts for a write to end. Swapping files
/// in takes a moment; only a stopped process or a hanging disk takes longer.
pub const WRITE_WAIT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
enum Kind {
    Shared,
    Exclusive,
}

/// A lock, held until it is dropped.
#[derive(Debug)]
pub struct Held(File);

impl Drop for Held {
    fn drop(&mut self) {
        // Unlocked, not only closed: a child process between fork and exec has a copy of the
        // descriptor, which would keep the lock a moment longer.
        // SAFETY: the descriptor is open as long as `self.0` lives.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// `Ok(false)`: another holder has it.
fn try_flock(file: &File, kind: Kind) -> std::io::Result<bool> {
    let operation = match kind {
        Kind::Shared => libc::LOCK_SH,
        Kind::Exclusive => libc::LOCK_EX,
    } | libc::LOCK_NB;
    // SAFETY: the descriptor is open as long as `file` lives.
    if unsafe { libc::flock(file.as_raw_fd(), operation) } == 0 {
        return Ok(true);
    }
    let e = std::io::Error::last_os_error();
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted => Ok(false),
        _ => Err(e),
    }
}

/// Locks a file only this process knows yet; `None` where the file system has no locks.
pub(crate) fn own(file: File) -> Option<Held> {
    match try_flock(&file, Kind::Exclusive) {
        Ok(true) => Some(Held(file)),
        _ => None,
    }
}

/// Whether some process holds the lock on `path` that [`own`] took. Asking takes a shared lock,
/// so two that ask at once do not see each other.
pub(crate) fn is_held(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    match try_flock(&file, Kind::Shared) {
        Ok(free) => {
            drop(Held(file));
            !free
        }
        // It could be locked, so it can be asked; if not, better too careful.
        Err(_) => true,
    }
}

fn file_of(dirs: &Dirs, game: &str, what: &str) -> PathBuf {
    // By hash: two titles can have the same slug, and a title can be longer than a file name.
    dirs.locks()
        .join(format!("{}.{what}", &sha256_hex(game.as_bytes())[..32]))
}

fn open(path: &Path) -> std::io::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

/// One try. A file system without locks gives the lock to everyone, as before there were any:
/// the agent keeps working there, protected only inside each process.
fn attempt(file: File) -> Result<Held, File> {
    match try_flock(&file, Kind::Exclusive) {
        Ok(true) => Ok(Held(file)),
        Ok(false) => Err(file),
        Err(e) => {
            tracing::warn!("this folder has no locks, other agent processes are not waited for: {e}");
            Ok(Held(file))
        }
    }
}

/// The lock on all work on `game`; [`Refusal::Busy`] when another process still has it after
/// `patience`.
pub async fn work(dirs: &Dirs, game: &str, patience: Duration) -> anyhow::Result<Held> {
    let mut file = open(&file_of(dirs, game, "work"))?;
    let started = Instant::now();
    loop {
        file = match attempt(file) {
            Ok(held) => return Ok(held),
            Err(file) if started.elapsed() < patience => file,
            Err(_) => return Err(Refusal::Busy.into()),
        };
        tokio::time::sleep(RETRY).await;
    }
}

/// The turn to change `game`'s files on the disk. Blocks the thread.
pub fn write_turn(dirs: &Dirs, game: &str, patience: Duration) -> anyhow::Result<Held> {
    let mut file = open(&file_of(dirs, game, "write"))?;
    let started = Instant::now();
    loop {
        file = match attempt(file) {
            Ok(held) => return Ok(held),
            Err(file) if started.elapsed() < patience => file,
            Err(_) => return Err(Refusal::Busy.into()),
        };
        std::thread::sleep(RETRY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn one_holder_per_game_and_the_next_one_waits_its_time_only() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(dir.path());
        let short = Duration::from_millis(100);
        let held = work(&dirs, "A", short).await.unwrap();
        let _other = work(&dirs, "B", short).await.unwrap();
        let _write = write_turn(&dirs, "A", short).unwrap();
        let refused = work(&dirs, "A", short).await.unwrap_err();
        assert_eq!(refused.downcast_ref::<Refusal>(), Some(&Refusal::Busy));
        assert!(write_turn(&dirs, "A", short).is_err());
        drop(held);
        work(&dirs, "A", short).await.unwrap();
    }

    #[tokio::test]
    async fn a_waiting_flow_goes_on_when_the_other_is_done() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(dir.path());
        let held = work(&dirs, "A", Duration::ZERO).await.unwrap();
        let waiting = tokio::spawn(async move { work(&dirs, "A", Duration::from_secs(10)).await });
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!waiting.is_finished());
        drop(held);
        waiting.await.unwrap().unwrap();
    }
}
