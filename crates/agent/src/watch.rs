//! Backing up the moment a save changes: the folders the saves are in are watched, and once a
//! game's files have been quiet for a while (a game writes a save in several steps), the new
//! state is recorded. Nothing here writes saves.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use notify::RecursiveMode;
use spielstand_core::stamp::Stamp;
use tokio::sync::mpsc;

/// Which games a changed path belongs to: those of the deepest watched folder containing it. Several
/// games may keep their saves in one folder.
pub fn games_for<'a>(path: &Path, folders: &'a [(PathBuf, String)]) -> Vec<&'a str> {
    if path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().contains(".spielstand-"))
    {
        return vec![];
    }
    let around = || folders.iter().filter(|(dir, _)| path.starts_with(dir));
    let deepest = around().map(|(dir, _)| dir.components().count()).max();
    around()
        .filter(|(dir, _)| Some(dir.components().count()) == deepest)
        .map(|(_, game)| game.as_str())
        .collect()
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

    /// Retry a capture that exhausted its attempts, or that another process of the agent held
    /// up, even if no further event arrives.
    pub(crate) fn retry_if_unstable(&mut self, game: &str, error: &anyhow::Error, now: Instant) {
        if error.downcast_ref::<crate::disk::UnstableSnapshot>().is_some()
            || crate::gate::refusal(error).is_some()
        {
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

/// What the watcher reports.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    /// Something changed at this path.
    At(PathBuf),
    /// This path was removed; if it is a watched folder, its watch ended with it.
    Removed(PathBuf),
    /// Events were lost (the kernel's queue overflowed): any watched game may have changed.
    Lost,
}

/// A watcher without folders yet; changes arrive on the receiver, and it stops when dropped.
pub fn watcher() -> anyhow::Result<(notify::RecommendedWatcher, mpsc::UnboundedReceiver<Change>)> {
    let (tx, rx) = mpsc::unbounded_channel();
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
        Ok(event) if event.need_rescan() => {
            let _ = tx.send(Change::Lost);
        }
        Ok(event) if !matches!(event.kind, notify::EventKind::Access(_)) => {
            let removed = matches!(event.kind, notify::EventKind::Remove(_));
            for path in event.paths {
                let _ = tx.send(if removed {
                    Change::Removed(path)
                } else {
                    Change::At(path)
                });
            }
        }
        Ok(_) => {}
        Err(_) => {
            let _ = tx.send(Change::Lost);
        }
    })?;
    Ok((watcher, rx))
}

/// Which folder is there: a folder deleted and made again is another one, and its watch ended
/// with the old one.
type Identity = Option<(u64, u64)>;

fn identity(folder: &Path) -> Identity {
    Stamp::of(folder).ok().map(|stamp| stamp.identity())
}

/// The folders being watched, and which folder each was when its watch began.
pub type Watched = BTreeMap<PathBuf, Identity>;

/// A watched folder was removed: it is watched anew at the next `rewatch` if it is there again.
pub fn removed(watched: &mut Watched, path: &Path) {
    watched.remove(path);
}

/// Watches `wanted`, each without the folders below it: a save folder may be the home folder, and
/// the folders below hold their own saves only if they are in `wanted` too. Only the difference
/// to `watched` is changed. Returns the folders watched from now on that were not before (new,
/// or made again since): a save written there before has sent no event.
pub fn rewatch(
    watcher: &mut impl notify::Watcher,
    watched: &mut Watched,
    wanted: &BTreeSet<PathBuf>,
) -> BTreeSet<PathBuf> {
    let gone: Vec<PathBuf> = watched.keys().filter(|f| !wanted.contains(*f)).cloned().collect();
    for folder in gone {
        watched.remove(&folder);
        let _ = watcher.unwatch(&folder);
    }
    let mut new = BTreeSet::new();
    for folder in wanted {
        let now = identity(folder);
        if watched
            .get(folder)
            .is_some_and(|then| *then == now && now.is_some())
        {
            continue;
        }
        let _ = watcher.unwatch(folder);
        match watcher.watch(folder, RecursiveMode::NonRecursive) {
            Ok(()) => {
                watched.insert(folder.clone(), now);
            }
            Err(e) => {
                watched.remove(folder);
                tracing::warn!("cannot watch {}: {e}", folder.display());
            }
        }
        new.insert(folder.clone());
    }
    new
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
        assert_eq!(games_for(Path::new("/h/.local/share/B/s.sav"), &folders), ["B"]);
        assert_eq!(games_for(Path::new("/h/.local/share/x.sav"), &folders), ["A"]);
        assert!(games_for(Path::new("/elsewhere/x"), &folders).is_empty());
        assert!(
            games_for(Path::new("/h/.local/share/B/.s.sav.spielstand-new"), &folders).is_empty(),
            "the agent's own staging files"
        );
    }

    #[test]
    fn a_path_in_a_folder_two_games_share_belongs_to_both() {
        let folder = |dir: &str, game: &str| (PathBuf::from(dir), game.to_string());
        let folders = [
            folder("/h/saves", "Part 1"),
            folder("/h", "Other"),
            folder("/h/saves", "Part 2"),
        ];
        assert_eq!(
            games_for(Path::new("/h/saves/slot.sav"), &folders),
            ["Part 1", "Part 2"]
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
        let (mut watcher, mut rx) = watcher().unwrap();
        rewatch(&mut watcher, &mut Watched::new(), &BTreeSet::from([dir.clone()]));
        std::fs::write(dir.join("a.sav"), "1").unwrap();
        let change = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(change, Change::At(path) if path.starts_with(&dir)));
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
        let (mut watcher, mut rx) = watcher().unwrap();
        rewatch(&mut watcher, &mut Watched::new(), &BTreeSet::from([dir.clone()]));
        std::fs::write(below.join("other.dat"), "1").unwrap();
        std::fs::write(dir.join("game.sav"), "1").unwrap();
        let change = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(change, Change::At(dir.join("game.sav")));
    }

    #[tokio::test]
    async fn only_the_difference_is_watched_anew_and_a_folder_made_again_counts_as_new() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let (mut watcher, mut rx) = watcher().unwrap();
        let mut watched = Watched::new();
        let both = BTreeSet::from([a.clone(), b.clone()]);
        assert_eq!(rewatch(&mut watcher, &mut watched, &both), both);
        assert!(rewatch(&mut watcher, &mut watched, &both).is_empty());
        // `b` is no longer wanted: its changes no longer arrive.
        let only_a = BTreeSet::from([a.clone()]);
        assert!(rewatch(&mut watcher, &mut watched, &only_a).is_empty());
        std::fs::write(b.join("x"), "1").unwrap();
        // `a` deleted and made again: the old watch ended with it.
        std::fs::remove_dir(&a).unwrap();
        // Windows removes a watched folder only when the watch lets go of it, a moment later.
        for _ in 0..100 {
            if std::fs::create_dir(&a).is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        while let Ok(Some(change)) = tokio::time::timeout(Duration::from_millis(300), rx.recv()).await {
            if let Change::Removed(path) = change {
                removed(&mut watched, &path);
            }
        }
        assert_eq!(rewatch(&mut watcher, &mut watched, &only_a), only_a);
        std::fs::write(a.join("save"), "1").unwrap();
        let change = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(change, Change::At(a.join("save")));
    }
}
