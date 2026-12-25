//! The markers of games started through the wrapper, one file each.
//!
//! A marker counts while its wrapper holds the lock on it (see `locks`), so one left behind by a
//! crash or a power cut never does, whichever process has the wrapper's number now.

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use crate::{
    config::Dirs,
    locks::{self, Held},
};

/// The third line of a marker that is locked. Agents up to 0.3.16 wrote only their process
/// number and the game, and read only those two lines.
const LOCKED: &str = "locked";

/// A game started through the wrapper, until this is dropped.
pub struct Lock {
    marker: PathBuf,
    _held: Option<Held>,
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.marker);
    }
}

/// Marks `game` as started through the wrapper until the returned guard is dropped. Once this
/// returned, no other process of the agent changes the game's saves: a write that had begun is
/// over (waited for up to [`locks::WRITE_WAIT`], a game must start), and a later one sees the
/// marker.
pub fn lock(dirs: &Dirs, game: &str) -> anyhow::Result<Lock> {
    let lock = mark(dirs, game)?;
    if let Err(e) = locks::write_turn(dirs, game, locks::WRITE_WAIT) {
        tracing::warn!("{game}: starting without waiting for a write any longer: {e:#}");
    }
    Ok(lock)
}

fn mark(dirs: &Dirs, game: &str) -> anyhow::Result<Lock> {
    std::fs::create_dir_all(dirs.running())?;
    // Complete and locked before anyone looks at it. A name of its own: the same game can be
    // started twice, and the first to end must not take the other's marker away.
    let name = uuid::Uuid::new_v4().to_string();
    let unfinished = dirs.running().join(format!("{name}.new"));
    let mut file = std::fs::File::create(&unfinished)?;
    let held = locks::own(file.try_clone()?);
    let locked = if held.is_some() { LOCKED } else { "" };
    let marker = dirs.running().join(format!("{name}.lock"));
    let written = write!(file, "{}\n{game}\n{locked}\n", std::process::id())
        .and_then(|()| std::fs::rename(&unfinished, &marker));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&unfinished);
        return Err(e.into());
    }
    Ok(Lock { marker, _held: held })
}

/// Whether process `pid` is a wrapper: for markers without a lock, whose number may belong to
/// another process by now.
fn is_wrapper(pid: u32) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .is_ok_and(|cmd| cmd.split(|b| *b == 0).nth(1) == Some(&b"launch"[..]))
}

/// The wrapper's process number and its game, if the wrapper of this marker still lives.
fn read_marker(path: &Path) -> Option<(u32, String)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut lines = text.lines();
    let pid: u32 = lines.next()?.trim().parse().ok()?;
    let game = lines.next()?.to_string();
    let lives = match lines.next() {
        Some(LOCKED) => locks::is_held(path),
        _ => is_wrapper(pid),
    };
    if !lives {
        let _ = std::fs::remove_file(path);
    }
    lives.then_some((pid, game))
}

fn markers(dirs: &Dirs) -> Vec<(u32, String)> {
    let Ok(entries) = std::fs::read_dir(dirs.running()) else {
        return vec![];
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "lock"))
        .filter_map(|p| read_marker(&p))
        .collect()
}

/// Games currently held by a living wrapper.
pub fn wrapped(dirs: &Dirs) -> Vec<String> {
    markers(dirs).into_iter().map(|(_, game)| game).collect()
}

/// [`wrapped`], without what this process started itself.
pub fn wrapped_by_others(dirs: &Dirs) -> Vec<String> {
    markers(dirs)
        .into_iter()
        .filter(|(pid, _)| *pid != std::process::id())
        .map(|(_, game)| game)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapper_locks_are_released() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(dir.path());
        {
            let _lock = lock(&dirs, "Hades II").unwrap();
            assert_eq!(wrapped(&dirs), vec!["Hades II".to_string()]);
            assert!(wrapped_by_others(&dirs).is_empty(), "this process's own");
        }
        assert!(wrapped(&dirs).is_empty());
    }

    #[test]
    fn a_game_started_twice_runs_until_the_last_one_ends() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(dir.path());
        let first = lock(&dirs, "Hades").unwrap();
        let second = lock(&dirs, "Hades").unwrap();
        drop(first);
        assert_eq!(wrapped(&dirs), vec!["Hades".to_string()]);
        drop(second);
        assert!(wrapped(&dirs).is_empty());
    }

    /// The battery died while a wrapped game ran; after the start another process has the
    /// wrapper's number. This test's own number stands for it.
    #[test]
    fn a_marker_left_by_a_crash_does_not_count_whoever_has_its_number_now() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(dir.path());
        std::fs::create_dir_all(dirs.running()).unwrap();
        let pid = std::process::id();
        for (name, text) in [
            ("hades.lock", format!("{pid}\nHades\n")),
            ("new.lock", format!("{pid}\nHades II\nlocked\n")),
        ] {
            std::fs::write(dirs.running().join(name), text).unwrap();
        }
        assert!(wrapped(&dirs).is_empty());
        assert_eq!(
            std::fs::read_dir(dirs.running()).unwrap().count(),
            0,
            "cleared away"
        );
    }

    /// The agent was updated while a game started by the old one runs (there was none on Windows).
    #[cfg(unix)]
    #[test]
    fn the_marker_of_a_living_wrapper_of_an_older_agent_counts() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(dir.path());
        std::fs::create_dir_all(dirs.running()).unwrap();
        // A shell running a script named `launch`: its first argument is a wrapper's.
        std::fs::write(dir.path().join("launch"), "read line\n").unwrap();
        let mut wrapper = std::process::Command::new("/bin/sh")
            .arg("launch")
            .current_dir(dir.path())
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // Right after `spawn` it may not show its arguments yet; a wrapper marks itself later.
        while !is_wrapper(wrapper.id()) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::fs::write(
            dirs.running().join("hades.lock"),
            format!("{}\nHades\n", wrapper.id()),
        )
        .unwrap();
        assert_eq!(wrapped(&dirs), vec!["Hades".to_string()]);
        wrapper.kill().unwrap();
        wrapper.wait().unwrap();
        assert!(wrapped(&dirs).is_empty());
    }

    #[test]
    fn a_start_waits_for_a_write_in_progress() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(dir.path());
        let write = locks::write_turn(&dirs, "Hades", locks::WRITE_WAIT).unwrap();
        let d = dirs.clone();
        let start = std::thread::spawn(move || lock(&d, "Hades").unwrap());
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!start.is_finished());
        assert_eq!(
            wrapped(&dirs),
            vec!["Hades".to_string()],
            "the next write sees it already"
        );
        drop(write);
        start.join().unwrap();
    }
}
