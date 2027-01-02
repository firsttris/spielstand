//! Differences that are no progress: files a game writes next to its saves, such as its log. They
//! are backed up and loaded with the saves, but a change of nothing else is no new state, and two
//! states that differ in nothing else leave nothing to choose.

use std::collections::{BTreeMap, BTreeSet};

use spielstand_protocol::FileEntry;

/// Folders of crash reporters, wherever they are.
const CRASH_FOLDERS: &[&str] = &["backtracedb", "crashpad"];

/// What Gameloft's games keep for their usage statistics, next to the profile
/// (`Gameloft/<game>/<profile>/tracking/`): a file there comes and goes every few seconds.
const STATISTICS: (&str, &str) = ("gameloft", "tracking");

/// The file at `path` (portable) is a log, a crash report or usage statistics, never a save.
pub fn is_side_file(path: &str) -> bool {
    let lower = path.to_lowercase();
    let mut folders: Vec<&str> = lower.split('/').collect();
    let name = folders.pop().unwrap_or_default();
    let after = |first: &str, then: &str| {
        let at = folders.iter().position(|f| *f == first);
        at.is_some_and(|at| folders[at..].contains(&then))
    };
    name.ends_with(".log")
        || folders.iter().any(|f| CRASH_FOLDERS.contains(f))
        || after(STATISTICS.0, STATISTICS.1)
}

/// The paths of the files that are not the same in `a` and `b`.
fn differing<'a>(a: &'a [FileEntry], b: &'a [FileEntry]) -> BTreeSet<&'a str> {
    let by_path = |files: &'a [FileEntry]| -> BTreeMap<&'a str, &'a str> {
        files
            .iter()
            .map(|f| (f.path.as_str(), f.sha256.as_str()))
            .collect()
    };
    let (a, b) = (by_path(a), by_path(b));
    let paths = a.keys().chain(b.keys()).copied();
    paths.filter(|path| a.get(path) != b.get(path)).collect()
}

/// A game with nothing but such files may keep its progress in them after all.
fn has_saves(files: &[FileEntry]) -> bool {
    files.iter().any(|f| !is_side_file(&f.path))
}

/// `a` and `b` hold the same saves; only side files may differ.
pub fn same_saves(a: &[FileEntry], b: &[FileEntry]) -> bool {
    same_progress(a, b, |_| false)
}

/// `a` and `b` differ in nothing but side files and settings, which `is_config` recognises by path.
pub fn same_progress(a: &[FileEntry], b: &[FileEntry], is_config: impl Fn(&str) -> bool) -> bool {
    let side_files_count = !(has_saves(a) && has_saves(b));
    !a.is_empty()
        && !b.is_empty()
        && differing(a, b)
            .into_iter()
            .all(|path| (!side_files_count && is_side_file(path)) || is_config(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = "<prefix>/drive_c/users/<user>/AppData/LocalLow/Gameloft/Disney Dreamlight Valley";

    fn files(list: &[(&str, &str)]) -> Vec<FileEntry> {
        let entry = |(path, sha): &(&str, &str)| FileEntry {
            path: (*path).into(),
            size: 1,
            sha256: (*sha).into(),
        };
        list.iter().map(entry).collect()
    }

    #[test]
    fn logs_crash_reports_and_statistics_are_side_files() {
        for side in [
            "Player.log",
            "Player-prev-2026-11-02-17-34-50.log",
            "backtracedb/bt-breadcrumbs-0",
            "backtracedb/crashpad/settings.dat",
            "steam_default_r/tracking/a.1.1.034811.547.-428294268.slot",
            "steam_default_r/tracking/tracking.sess.info",
        ] {
            assert!(is_side_file(&format!("{GAME}/{side}")), "{side}");
        }
    }

    #[test]
    fn what_may_be_a_save_is_none() {
        for save in [
            &format!("{GAME}/steam_default_r/profile.json"),
            &format!("{GAME}/steam_default_r/local_storage.json"),
            "<home>/.local/share/Game/tracking/slot1.sav",
            "<home>/.local/share/Game/captains.log.sav",
            "<home>/.local/share/Game/log/slot1",
            "<home>/tracking/Gameloft/slot1",
        ] {
            assert!(!is_side_file(save), "{save}");
        }
    }

    #[test]
    fn a_changed_added_or_removed_log_leaves_the_same_saves() {
        let before = files(&[("save", "1"), ("a.log", "1")]);
        for after in [
            files(&[("save", "1"), ("a.log", "2")]),
            files(&[("save", "1")]),
            files(&[("save", "1"), ("a.log", "1"), ("b.log", "1")]),
        ] {
            assert!(same_saves(&before, &after) && same_saves(&after, &before));
        }
    }

    #[test]
    fn a_changed_added_or_removed_save_is_another_state() {
        let before = files(&[("save", "1"), ("a.log", "1")]);
        for after in [
            files(&[("save", "2"), ("a.log", "1")]),
            files(&[("a.log", "1")]),
            files(&[("save", "1"), ("save2", "1"), ("a.log", "1")]),
            files(&[]),
        ] {
            assert!(!same_saves(&before, &after) && !same_saves(&after, &before));
        }
    }

    #[test]
    fn where_there_is_nothing_else_the_logs_count() {
        assert!(!same_saves(&files(&[("a.log", "1")]), &files(&[("a.log", "2")])));
    }

    #[test]
    fn settings_are_no_progress_but_another_state() {
        let (a, b) = (
            files(&[("save", "1"), ("video.txt", "1")]),
            files(&[("save", "1")]),
        );
        let is_config = |path: &str| path == "video.txt";
        assert!(same_progress(&a, &b, is_config));
        assert!(!same_saves(&a, &b));
        let other = files(&[("save", "2"), ("video.txt", "1")]);
        assert!(!same_progress(&a, &other, is_config));
    }
}
