//! Backing up the moment a save changes: the folders the saves are in are watched, and once a
//! game's files have been quiet for a while (a game writes a save in several steps), the new
//! state is recorded. Nothing here writes saves.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use notify::{RecursiveMode, Watcher};
use tokio::sync::mpsc;

/// Which game a changed path belongs to: the game of the deepest watched folder containing it.
pub fn game_for<'a>(path: &Path, folders: &'a [(PathBuf, String)]) -> Option<&'a str> {
    if path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().contains(".spielstand-"))
    {
        return None;
    }
    folders
        .iter()
        .filter(|(dir, _)| path.starts_with(dir))
        .max_by_key(|(dir, _)| dir.as_os_str().len())
        .map(|(_, game)| game.as_str())
}

/// Games whose files changed, each due once it was quiet for `quiet`.
#[derive(Debug)]
pub struct Debounce {
    quiet: Duration,
    last: BTreeMap<String, Instant>,
}

impl Debounce {
    pub fn new(quiet: Duration) -> Self {
        Self {
            quiet,
            last: BTreeMap::new(),
        }
    }

    pub fn touch(&mut self, game: &str, now: Instant) {
        self.last.insert(game.to_string(), now);
    }

    /// Retry a capture that exhausted its attempts even if no further event arrives.
    pub(crate) fn retry_if_unstable(&mut self, game: &str, error: &anyhow::Error, now: Instant) {
        if error.downcast_ref::<crate::disk::UnstableSnapshot>().is_some() {
            self.touch(game, now);
        }
    }

    /// The games that are due now; they are forgotten until they change again.
    pub fn due(&mut self, now: Instant) -> Vec<String> {
        let due: Vec<String> = self
            .last
            .iter()
            .filter(|(_, at)| now.duration_since(**at) >= self.quiet)
            .map(|(g, _)| g.clone())
            .collect();
        for g in &due {
            self.last.remove(g);
        }
        due
    }

    /// How long until the next game is due, if any is waiting.
    pub fn next_in(&self, now: Instant) -> Option<Duration> {
        self.last
            .values()
            .map(|at| self.quiet.saturating_sub(now.duration_since(*at)))
            .min()
    }
}

/// The folders to watch for a game: the folder of each of its save files. Not the deepest folder
/// they share: for saves spread over the home folder and a Wine prefix on another drive that is
/// `/`, and watching it walks the whole system (`/proc` included) until memory runs out.
pub fn save_folders(files: &[PathBuf]) -> BTreeSet<PathBuf> {
    files
        .iter()
        .filter_map(|f| f.parent())
        .map(Path::to_path_buf)
        .collect()
}

/// Watches `folders`, each without the folders below it: a save folder may be the home folder,
/// and the folders below hold their own saves only if they are in `folders` too. A save in a
/// folder that appears later is seen at the next rewatch. Changed paths arrive on the receiver;
/// the watcher stops when it is dropped.
pub fn watch(
    folders: &[PathBuf],
) -> anyhow::Result<(notify::RecommendedWatcher, mpsc::UnboundedReceiver<PathBuf>)> {
    let (tx, rx) = mpsc::unbounded_channel();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event
            && !matches!(event.kind, notify::EventKind::Access(_))
        {
            for path in event.paths {
                let _ = tx.send(path);
            }
        }
    })?;
    for folder in folders {
        if let Err(e) = watcher.watch(folder, RecursiveMode::NonRecursive) {
            tracing::warn!("cannot watch {}: {e}", folder.display());
        }
    }
    Ok((watcher, rx))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_belongs_to_the_deepest_watched_folder() {
        let folders = vec![
            (PathBuf::from("/h/.local/share"), "A".to_string()),
            (PathBuf::from("/h/.local/share/B"), "B".to_string()),
        ];
        assert_eq!(
            game_for(Path::new("/h/.local/share/B/s.sav"), &folders),
            Some("B")
        );
        assert_eq!(game_for(Path::new("/h/.local/share/x.sav"), &folders), Some("A"));
        assert_eq!(game_for(Path::new("/elsewhere/x"), &folders), None);
        assert_eq!(
            game_for(Path::new("/h/.local/share/B/.s.sav.spielstand-new"), &folders),
            None,
            "the agent's own staging files"
        );
    }

    #[test]
    fn a_game_is_due_once_its_files_are_quiet() {
        let start = Instant::now();
        let mut d = Debounce::new(Duration::from_secs(10));
        d.touch("A", start);
        d.touch("B", start + Duration::from_secs(4));
        assert!(d.due(start + Duration::from_secs(9)).is_empty());
        assert_eq!(
            d.next_in(start + Duration::from_secs(9)),
            Some(Duration::from_secs(1))
        );
        d.touch("A", start + Duration::from_secs(9));
        assert_eq!(d.due(start + Duration::from_secs(14)), vec!["B".to_string()]);
        assert_eq!(d.due(start + Duration::from_secs(19)), vec!["A".to_string()]);
        assert!(d.due(start + Duration::from_secs(60)).is_empty());
        assert_eq!(d.next_in(start), None);
    }

    #[test]
    fn an_unstable_capture_is_due_again_without_another_event() {
        let start = Instant::now();
        let quiet = Duration::from_secs(10);
        let mut d = Debounce::new(quiet);
        d.touch("A", start);
        assert_eq!(d.due(start + quiet), vec!["A"]);
        let error = anyhow::Error::new(crate::disk::UnstableSnapshot { game: "A".into() });
        d.retry_if_unstable("A", &error.context("backup failed"), start + quiet);
        assert!(d.due(start + quiet + Duration::from_secs(9)).is_empty());
        assert_eq!(d.due(start + quiet * 2), vec!["A"]);
        d.retry_if_unstable("A", &anyhow::anyhow!("disk full"), start + quiet * 2);
        assert!(d.next_in(start + quiet * 2).is_none());
    }

    #[tokio::test]
    async fn changes_on_disk_arrive() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("saves");
        std::fs::create_dir_all(&dir).unwrap();
        let (_watcher, mut rx) = watch(std::slice::from_ref(&dir)).unwrap();
        std::fs::write(dir.join("a.sav"), "1").unwrap();
        let path = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(path.starts_with(&dir));
    }

    #[test]
    fn saves_far_apart_are_watched_in_their_own_folders_not_from_the_root() {
        let files = [
            PathBuf::from("/home/u/.config/Game/settings.sav"),
            PathBuf::from("/home/u/.config/Game/slot1.sav"),
            PathBuf::from("/mnt/games/prefix/drive_c/users/u/Saved Games/Game/slot2.sav"),
        ];
        assert_eq!(
            save_folders(&files),
            BTreeSet::from([
                PathBuf::from("/home/u/.config/Game"),
                PathBuf::from("/mnt/games/prefix/drive_c/users/u/Saved Games/Game"),
            ])
        );
        assert!(save_folders(&[]).is_empty());
    }

    #[tokio::test]
    async fn folders_below_a_watched_folder_are_not_watched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("home");
        let below = dir.join("big").join("tree");
        std::fs::create_dir_all(&below).unwrap();
        let (_watcher, mut rx) = watch(std::slice::from_ref(&dir)).unwrap();
        std::fs::write(below.join("other.dat"), "1").unwrap();
        std::fs::write(dir.join("game.sav"), "1").unwrap();
        let path = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(path, dir.join("game.sav"));
    }
}
