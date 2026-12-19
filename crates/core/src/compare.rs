//! States of a game compared file by file, from their common ancestor: which files each side
//! changed, added or removed, and which files more than one side changed differently.
//!
//! Files are compared by their SHA-256 alone; the time a file was written says nothing.

use std::collections::{BTreeMap, BTreeSet};

use spielstand_protocol::{ConflictFile, FileChange, FileEntry, SideFile};

type Files<'a> = BTreeMap<&'a str, &'a FileEntry>;

fn by_path(files: &[FileEntry]) -> Files<'_> {
    files.iter().map(|f| (f.path.as_str(), f)).collect()
}

fn sha<'a>(files: &Files<'a>, path: &str) -> Option<&'a str> {
    files.get(path).map(|f| f.sha256.as_str())
}

fn change(ancestor: Option<&str>, side: Option<&str>) -> FileChange {
    match (ancestor, side) {
        (None, None) => FileChange::Absent,
        (None, Some(_)) => FileChange::Added,
        (Some(_), None) => FileChange::Removed,
        (Some(a), Some(s)) if a == s => FileChange::Unchanged,
        (Some(_), Some(_)) => FileChange::Changed,
    }
}

/// Every file that differs between the sides or from the ancestor, by path. Without an
/// ancestor (`None`) the sides are only compared with each other and no change is known.
pub fn compare(ancestor: Option<&[FileEntry]>, sides: &[&[FileEntry]]) -> Vec<ConflictFile> {
    let ancestor = ancestor.map(by_path);
    let sides: Vec<Files<'_>> = sides.iter().map(|s| by_path(s)).collect();
    let paths: BTreeSet<&str> = sides
        .iter()
        .chain(ancestor.iter())
        .flat_map(|files| files.keys().copied())
        .collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let base = ancestor.as_ref().map(|a| sha(a, path));
            let shas: Vec<Option<&str>> = sides.iter().map(|s| sha(s, path)).collect();
            let sides_agree = shas.windows(2).all(|w| w[0] == w[1]);
            let untouched = base.is_some_and(|b| shas.iter().all(|s| *s == b));
            if untouched || (base.is_none() && sides_agree) {
                return None;
            }
            // The distinct contents the sides changed the file to; more than one is a clash.
            let changed_to: BTreeSet<Option<&str>> = shas
                .iter()
                .filter(|s| base.is_some_and(|b| **s != b))
                .copied()
                .collect();
            Some(ConflictFile {
                path: path.to_string(),
                ancestor_size: ancestor.as_ref().and_then(|a| a.get(path)).map(|f| f.size),
                sides: sides
                    .iter()
                    .zip(&shas)
                    .map(|(files, s)| SideFile {
                        size: files.get(path).map(|f| f.size),
                        change: base.map(|b| change(b, *s)),
                    })
                    .collect(),
                sides_agree,
                clash: changed_to.len() > 1,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn f(path: &str, sha: &str) -> FileEntry {
        FileEntry {
            path: path.into(),
            size: sha.len() as u64,
            sha256: sha.into(),
        }
    }

    #[test]
    fn different_slots_changed_on_each_side_do_not_clash() {
        let ancestor = [f("slot1", "a1"), f("slot2", "a2"), f("index", "i")];
        let here = [f("slot1", "b1"), f("slot2", "a2"), f("index", "i")];
        let there = [f("slot1", "a1"), f("slot2", "c22"), f("index", "i")];
        let files = compare(Some(&ancestor), &[&here, &there]);
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["slot1", "slot2"],
            "the index is the same everywhere"
        );
        assert!(files.iter().all(|f| !f.clash && !f.sides_agree));
        assert_eq!(files[0].sides[0].change, Some(FileChange::Changed));
        assert_eq!(files[0].sides[1].change, Some(FileChange::Unchanged));
        assert_eq!(files[1].sides[1].size, Some(3));
        assert_eq!(files[1].ancestor_size, Some(2));
    }

    #[test]
    fn the_same_file_changed_differently_clashes() {
        let ancestor = [f("save", "a")];
        let files = compare(Some(&ancestor), &[&[f("save", "b")], &[f("save", "c")]]);
        assert!(files[0].clash);
        let removed = compare(Some(&ancestor), &[&[], &[f("save", "c")]]);
        assert!(removed[0].clash, "removing a file and changing it is a clash too");
        assert_eq!(removed[0].sides[0].change, Some(FileChange::Removed));
    }

    #[test]
    fn the_same_change_on_both_sides_agrees() {
        let ancestor = [f("save", "a")];
        let files = compare(Some(&ancestor), &[&[f("save", "b")], &[f("save", "b")]]);
        assert!(files[0].sides_agree && !files[0].clash);
    }

    #[test]
    fn without_an_ancestor_only_the_sides_are_compared() {
        let here = [f("save", "b"), f("same", "s")];
        let there = [f("save", "c"), f("same", "s"), f("new", "n")];
        let files = compare(None, &[&here, &there]);
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["new", "save"]
        );
        assert!(files.iter().all(|f| f.sides.iter().all(|s| s.change.is_none())));
        assert!(files.iter().all(|f| !f.clash), "a clash needs a known ancestor");
        assert_eq!(files[0].sides[0].size, None);
    }

    proptest! {
        /// A file is listed exactly when some side has other content than the ancestor, or,
        /// without one, when the sides disagree; it clashes only if two sides changed it to
        /// different contents.
        #[test]
        fn listed_and_clashing_files_follow_their_contents(
            states in proptest::collection::vec(proptest::collection::vec(proptest::option::of(0u8..3), 3), 3),
            known in any::<bool>(),
        ) {
            // states[side][path]: the content of path 0..3 on the ancestor (side 0) and two sides.
            let files = |s: &[Option<u8>]| -> Vec<FileEntry> {
                s.iter().enumerate().filter_map(|(p, c)| c.map(|c| f(&format!("p{p}"), &format!("h{c}")))).collect()
            };
            let (ancestor, a, b) = (files(&states[0]), files(&states[1]), files(&states[2]));
            let out = compare(known.then_some(ancestor.as_slice()), &[&a, &b]);
            let paths = states[0].iter().zip(&states[1]).zip(&states[2]);
            for (p, ((base, x), y)) in paths.enumerate() {
                let (base, x, y) = (*base, *x, *y);
                let listed = out.iter().find(|f| f.path == format!("p{p}"));
                let expect_listed = if known { x != base || y != base } else { x != y };
                prop_assert_eq!(listed.is_some(), expect_listed);
                if let Some(row) = listed {
                    prop_assert_eq!(row.clash, known && x != base && y != base && x != y);
                    prop_assert_eq!(row.sides_agree, x == y);
                }
            }
        }
    }
}
