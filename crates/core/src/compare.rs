//! States of a game compared file by file, from their common ancestor: which files each side
//! changed, added or removed, and which files more than one side changed differently.
//!
//! Files are compared by their SHA-256 alone; the time a file was written says nothing.
//! A Linux home written out (`/var/home/<user>/…`, from an agent that did not know its home by
//! that path) counts as `<home>/…`: the same file on both sides is never a difference.

use std::collections::{BTreeMap, BTreeSet};

use spielstand_protocol::{ConflictFile, FileChange, FileEntry, SideFile};

use crate::portable::linux_home_to_portable;

type Files<'a> = BTreeMap<String, &'a FileEntry>;

/// Files by path, a written-out home as `<home>`; by their own paths when that would put two
/// files on one path (such a version keeps its paths on the server too), so none is dropped.
fn by_path(files: &[FileEntry]) -> Files<'_> {
    let portable: Files<'_> = files
        .iter()
        .map(|f| (linux_home_to_portable(&f.path), f))
        .collect();
    if portable.len() == files.len() {
        portable
    } else {
        files.iter().map(|f| (f.path.clone(), f)).collect()
    }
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
        .flat_map(|files| files.keys().map(String::as_str))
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

/// Which side a file of a merged state comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Head,
    Branch,
}

/// "Keep both": every file as the side that changed it since `ancestor`, as the head where
/// neither did (or both made the same change); a file a side removed stays removed. `None` when
/// a file clashes (both changed it differently), a side changed nothing since the ancestor (then
/// keeping both is just choosing one), or no file would be left: a state is never empty (a PC
/// never records one, and loading one writes nothing).
pub fn merge(
    ancestor: &[FileEntry],
    head: &[FileEntry],
    branch: &[FileEntry],
) -> Option<Vec<(FileEntry, Side)>> {
    let (a, h, b) = (by_path(ancestor), by_path(head), by_path(branch));
    let paths: BTreeSet<&str> = a
        .keys()
        .chain(h.keys())
        .chain(b.keys())
        .map(String::as_str)
        .collect();
    let changed = |side: &Files<'_>| paths.iter().any(|p| sha(side, p) != sha(&a, p));
    if !changed(&h) || !changed(&b) {
        return None;
    }
    let mut out = vec![];
    for path in paths {
        let (base, ours, theirs) = (sha(&a, path), sha(&h, path), sha(&b, path));
        if ours != base && theirs != base && ours != theirs {
            return None;
        }
        let (files, side) = if theirs != base {
            (&b, Side::Branch)
        } else {
            (&h, Side::Head)
        };
        if let Some(file) = files.get(path) {
            out.push(((*file).clone(), side));
        }
    }
    (!out.is_empty()).then_some(out)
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

    /// Broken Sword 5's saves as the Steam Deck and a Bazzite PC (`/home` links to `/var/home`)
    /// stored the same files.
    const BROKEN_SWORD_5: [(&str, u64, &str); 10] = [
        (
            "BS5Save_0.000",
            21738,
            "f10f98f63b26bfa82fe517455773237f9ea94835501902f0f446f75974624726",
        ),
        (
            "BS5Save_0.001",
            12713,
            "871e1a4b9d477f96ef59c6ddc974fa92fd6aa730966813dcd6c190b03bf5a5fc",
        ),
        (
            "BS5Save_0.002",
            14657,
            "2bbe8cc6924ac619d4cab478361a79c2dbd2ae9b5a26bcd3b4cb78e391d24bf1",
        ),
        (
            "BS5Save_0.003",
            16175,
            "424507b4d5890df54c9658d4c648c36195a4b830992ce1b0f446a5fdc10ecb15",
        ),
        (
            "BS5Save_0.004",
            19398,
            "43de279a5bac22db5a5c865dbb670ab33a0292c820122109e3db545008dbbc8a",
        ),
        (
            "BS5Save_0.005",
            21716,
            "6e945c15df48a9cc00565c7ec0f6461e7ca706e2b5d80d9872f613c79b71a01c",
        ),
        (
            "BS5Save_0.006",
            9334,
            "c488cf250856a2fd29227b85779bb4c4988567f0915b8c5391c011732a3c8a03",
        ),
        (
            "BS5Save_0.007",
            10878,
            "7d21fe5fe891f90f12c244b3cdea09416c75bc49aa674d7217e9c5abd8976732",
        ),
        (
            "BS5Save_0.008",
            11817,
            "82fefb2b495cbe83698037cc59d4d60ca8cdc78340da092b000af3679dc6f816",
        ),
        (
            "vt7.ini",
            159,
            "a7c9a0629deb995d2ae5ea6ef96c3eb430673c878892ac839578b45ebb28e9a2",
        ),
    ];

    fn broken_sword(home: &str) -> Vec<FileEntry> {
        BROKEN_SWORD_5
            .iter()
            .map(|(name, size, sha)| FileEntry {
                path: format!("{home}/.bs5/{name}"),
                size: *size,
                sha256: sha.to_string(),
            })
            .collect()
    }

    #[test]
    fn the_same_files_under_a_written_out_home_do_not_differ() {
        let (deck, bazzite) = (broken_sword("<home>"), broken_sword("/var/home/tristan"));
        assert_eq!(compare(None, &[&deck, &bazzite]), vec![]);
        assert_eq!(
            compare(Some(&broken_sword("/home/tristan")), &[&deck, &bazzite]),
            vec![]
        );

        let mut changed = bazzite.clone();
        changed[9].sha256 = "other".into();
        let files = compare(None, &[&deck, &changed]);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "<home>/.bs5/vt7.ini");
        assert!(!files[0].sides_agree);
    }

    #[test]
    fn two_files_one_written_out_home_would_merge_into_are_both_kept() {
        // A version the server leaves alone because two of its files would get one path
        // (`home_paths::rewritten`): keeping both sides must still keep both files.
        let both = |h: &str| {
            vec![
                f("/home/tristan/.game/slot", "a"),
                f("/var/home/tristan/.game/slot", "b"),
                f("<home>/.game/index", h),
            ]
        };
        let ancestor = both("i");
        let head = both("i2");
        let mut branch = both("i");
        branch.push(f("<home>/.game/new", "n"));
        let merged = merge(&ancestor, &head, &branch).unwrap();
        let paths: BTreeSet<&str> = merged.iter().map(|(f, _)| f.path.as_str()).collect();
        assert_eq!(
            paths,
            BTreeSet::from([
                "/home/tristan/.game/slot",
                "/var/home/tristan/.game/slot",
                "<home>/.game/index",
                "<home>/.game/new"
            ])
        );
        assert_eq!(
            compare(Some(&ancestor), &[&head, &branch]).len(),
            2,
            "index and new differ, the two slots do not"
        );
        let mut other = both("i");
        other[0].sha256 = "c".into();
        assert_eq!(
            compare(Some(&ancestor), &[&ancestor, &other]).len(),
            1,
            "a changed slot is a difference"
        );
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

        /// A merge takes each file from the side that changed it and never invents content; it
        /// exists exactly when no file clashes, both sides changed something and a file is left.
        #[test]
        fn a_merge_keeps_every_change_of_both_sides(
            states in proptest::collection::vec(proptest::collection::vec(proptest::option::of(0u8..3), 3), 3),
        ) {
            let files = |s: &[Option<u8>]| -> Vec<FileEntry> {
                s.iter().enumerate().filter_map(|(p, c)| c.map(|c| f(&format!("p{p}"), &format!("h{c}")))).collect()
            };
            let (ancestor, head, branch) = (files(&states[0]), files(&states[1]), files(&states[2]));
            let triples: Vec<(Option<u8>, Option<u8>, Option<u8>)> =
                states[0].iter().zip(&states[1]).zip(&states[2]).map(|((a, h), b)| (*a, *h, *b)).collect();
            let clash = triples.iter().any(|(a, h, b)| h != a && b != a && h != b);
            let both_changed = triples.iter().any(|(a, h, _)| h != a) && triples.iter().any(|(a, _, b)| b != a);
            let left = triples.iter().any(|(a, h, b)| if b != a { b.is_some() } else { h.is_some() });
            let merged = merge(&ancestor, &head, &branch);
            prop_assert_eq!(merged.is_some(), !clash && both_changed && left);
            if let Some(merged) = merged {
                for (p, (a, h, b)) in triples.iter().enumerate() {
                    let want = if b != a { *b } else { *h };
                    let got = merged.iter().find(|(f, _)| f.path == format!("p{p}"));
                    prop_assert_eq!(got.map(|(f, _)| f.sha256.clone()), want.map(|c| format!("h{c}")));
                }
            }
        }
    }
}
