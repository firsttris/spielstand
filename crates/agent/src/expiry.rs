//! Files the agent keeps only for a while: packages of versions the server has (`cache`) and files
//! a load moved out of the way (`trash`). After 30 days they go, or they would fill a Steam Deck's
//! disk one save at a time. Packages the server refused (`outbox/rejected`) stay: it never had them.
//!
//! Deleting is the one thing here that cannot be put right again, so it is done only when
//! nothing speaks against it:
//! - never the package of a game's base (the state put back when a load fails) or of a version
//!   that waits for its upload;
//! - never what puts the state from before a load back that did not end (see `journal`);
//! - the age counts from when a file was last put there or used, which is the kernel's change
//!   time: a save moved to the trash keeps its own, much older time;
//! - at most once a day, and not in the first look after more than a month: then the PC was off for
//!   long, or its clock is wrong. The next day tells;
//! - only what the agent puts there itself.

use std::{
    ffi::OsStr,
    fs::File,
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use spielstand_core::stamp::Stamp;

use crate::{agent::Agent, config::Dirs, journal, kept};

const DAY: Duration = Duration::from_secs(24 * 3600);
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 3600);

/// `file` counts as put there now.
pub(crate) fn keep(file: &Path) {
    // Opened for writing: Windows changes no time through a file that is only read.
    let opened = File::options().write(true).open(file);
    if let Err(e) = opened.and_then(|f| f.set_modified(SystemTime::now())) {
        tracing::debug!("{}: {e}", file.display());
    }
}

/// Something that may go.
struct Old {
    path: PathBuf,
    /// The version it belongs to; `None` for the trash.
    version: Option<String>,
}

/// When `path`, or anything below it, last changed: by the kernel's clock, or by its own.
fn last_changed(path: &Path) -> io::Result<SystemTime> {
    walkdir::WalkDir::new(path)
        .into_iter()
        .map(|entry| {
            let entry = entry.map_err(io::Error::from)?;
            Ok(Stamp::of(entry.path())?.last_touched())
        })
        .try_fold(UNIX_EPOCH, |newest, at: io::Result<_>| Ok(newest.max(at?)))
}

/// What cannot be read, or changed in the future, is not old.
fn is_old(path: &Path, now: SystemTime) -> bool {
    last_changed(path).is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT_FOR))
}

/// The version a file of the cache belongs to.
fn version_of(name: &OsStr) -> Option<String> {
    let name = name.to_str()?;
    [".tar.zst", ".tar.partial"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

fn old_files(dirs: &Dirs, now: SystemTime) -> Vec<Old> {
    let packages = entries(&dirs.cache())
        .into_iter()
        .filter(|p| p.symlink_metadata().is_ok_and(|m| m.is_file()))
        .filter_map(|path| {
            let version = Some(version_of(path.file_name()?)?);
            Some(Old { path, version })
        });
    let trash = entries(&dirs.trash())
        .into_iter()
        .map(|path| Old { path, version: None });
    packages
        .chain(trash)
        .filter(|old| is_old(&old.path, now))
        .collect()
}

fn remove(path: &Path) -> io::Result<()> {
    match path.symlink_metadata()?.is_dir() {
        true => std::fs::remove_dir_all(path),
        false => std::fs::remove_file(path),
    }
}

/// Whether to look now, judged by when that was done last; notes that it was.
fn due(dirs: &Dirs, now: SystemTime) -> io::Result<bool> {
    let marker = dirs.last_tidied();
    let since = std::fs::metadata(&marker)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| now.duration_since(at).ok());
    if since.is_some_and(|s| s < DAY) {
        return Ok(false);
    }
    std::fs::create_dir_all(&dirs.data)?;
    File::create(&marker)?.set_modified(now)?;
    Ok(since.is_some_and(|s| s < KEPT_FOR))
}

impl Agent {
    /// Removes what was kept long enough; how many files and folders that were.
    pub async fn tidy(&self) -> anyhow::Result<usize> {
        self.tidy_at(SystemTime::now()).await
    }

    pub async fn tidy_at(&self, now: SystemTime) -> anyhow::Result<usize> {
        let dirs = self.dirs.clone();
        let old = tokio::task::spawn_blocking(move || {
            anyhow::Ok(match due(&dirs, now)? {
                true => old_files(&dirs, now),
                false => vec![],
            })
        })
        .await??;
        let mut removed = 0;
        for Old { path, version } in old {
            // Asked for each one right before, and its age again: a load may use it by now.
            let needed = match &version {
                Some(id) => self.store.needs_package(id).await? || journal::needs_package(&self.dirs, id),
                None => journal::needs_trash(&self.dirs, &path),
            };
            if needed || !is_old(&path, now) {
                continue;
            }
            match remove(&path) {
                Ok(()) => {
                    removed += 1;
                    version.iter().for_each(|id| kept::forget(&self.dirs, id));
                }
                Err(e) => tracing::warn!("{}: not removed: {e}", path.display()),
            }
        }
        if removed > 0 {
            tracing::info!("removed {removed} packages and trash folders older than 30 days");
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_file_counts_as_put_there_now() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.tar.zst");
        let long_ago = SystemTime::now() - 2 * KEPT_FOR;
        File::create(&path).unwrap().set_modified(long_ago).unwrap();
        keep(&path);
        assert!(path.metadata().unwrap().modified().unwrap() > long_ago + KEPT_FOR);
    }
}
