//! Swapping a version in, and what becomes of the files that were there.

use std::collections::BTreeMap;

use super::*;
use crate::{config::Dirs, engine::FakeScanner, locks};

/// A game whose version "new" goes to two places, of which the scanner knows only the first.
struct Fixture {
    dir: tempfile::TempDir,
    dirs: Dirs,
    scanner: FakeScanner,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join("known")).unwrap();
        std::fs::create_dir_all(home.join("unseen")).unwrap();
        Self {
            dirs: Dirs::under(dir.path()),
            scanner: FakeScanner {
                games: BTreeMap::from([("G".to_string(), vec![home.join("known")])]),
                anchors: portable::Anchors {
                    home,
                    roots: vec![],
                    windows: None,
                },
                ..Default::default()
            },
            dir,
        }
    }

    fn file(&self, rel: &str) -> PathBuf {
        self.dir.path().join("home").join(rel)
    }

    fn read(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.file(rel)).ok()
    }

    /// A version that holds `files`, with its package.
    fn version(&self, id: &str, files: &[(&str, &str)]) -> (VersionMeta, PathBuf) {
        let sources: Vec<Source> = files
            .iter()
            .enumerate()
            .map(|(n, (rel, content))| {
                let path = self.dir.path().join(format!("{id}-{n}"));
                std::fs::write(&path, content).unwrap();
                Source {
                    portable: format!("<home>/{rel}"),
                    path,
                }
            })
            .collect();
        let blob = self.dir.path().join(format!("{id}.tar.zst"));
        let packed = pack::pack(&sources, &blob).unwrap();
        let meta = VersionMeta {
            id: id.into(),
            game: "G".into(),
            parent: None,
            device: "d".into(),
            created_at: chrono::Utc::now(),
            trigger: spielstand_protocol::Trigger::Manual,
            session_seconds: None,
            content_hash: packed.content_hash,
            blob_sha256: packed.blob_sha256,
            blob_size: packed.blob_size,
            files: packed.files,
            prefix: None,
            title: None,
            merged_from: None,
        };
        (meta, blob)
    }

    /// Writes `new` over `old`, which is what the agent backed up.
    fn write(&self, new: &(VersionMeta, PathBuf), old: &(VersionMeta, PathBuf)) -> anyhow::Result<()> {
        let disk = Disk {
            dirs: &self.dirs,
            scanner: &self.scanner,
            prefix: None,
        };
        let before = Before {
            content_hash: Some(&old.0.content_hash),
            version: Some(&old.0),
            package: &|_| old.1.clone(),
        };
        let new = Package {
            meta: &new.0,
            blob: &new.1,
        };
        write_or_roll_back(disk, new, &before, || {
            locks::write_turn(&self.dirs, "G", locks::WRITE_WAIT)
        })
        .map(|_| ())
    }

    fn trashed(&self) -> Vec<String> {
        walkdir::WalkDir::new(self.dirs.trash())
            .into_iter()
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_file())
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect()
    }

    fn staged(&self) -> bool {
        ["known", "unseen"].iter().any(|d| {
            std::fs::read_dir(self.file(d))
                .unwrap()
                .any(|e| disk::is_staging(&e.unwrap().path()))
        })
    }
}

#[test]
fn a_file_in_a_target_s_place_that_is_in_no_version_goes_to_the_trash() {
    let f = Fixture::new();
    let old = f.version("old", &[("known/a", "old")]);
    let new = f.version("new", &[("known/a", "new")]);
    std::fs::write(f.file("known/a"), "old").unwrap();
    f.write(&new, &old).unwrap();
    assert_eq!(f.read("known/a").as_deref(), Some("new"));
    assert!(f.trashed().is_empty(), "the old state is a version");

    // The same version once more, with a place the scanner does not look at.
    let wider = f.version("wider", &[("known/a", "newer"), ("unseen/b", "b")]);
    std::fs::write(f.file("unseen/b"), "nobody backed this up").unwrap();
    // The check after writing finds one file less than the version has.
    assert!(f.write(&wider, &new).is_err());
    assert_eq!(f.read("known/a").as_deref(), Some("new"), "put back");
    assert_eq!(
        f.read("unseen/b").as_deref(),
        Some("nobody backed this up"),
        "also what was in no version"
    );
    assert!(!f.staged());
}

#[test]
fn saves_that_changed_after_the_backup_are_not_written_over() {
    let f = Fixture::new();
    let old = f.version("old", &[("known/a", "old")]);
    let new = f.version("new", &[("known/a", "new")]);
    std::fs::write(f.file("known/a"), "played since").unwrap();
    let refused = f.write(&new, &old).unwrap_err();
    assert_eq!(refused.downcast_ref::<Refusal>(), Some(&Refusal::Changed));
    assert_eq!(f.read("known/a").as_deref(), Some("played since"));
    assert!(!f.staged() && f.trashed().is_empty());
}

/// The same place several times within a second.
#[test]
fn nothing_in_the_trash_is_written_over() {
    let f = Fixture::new();
    let empty = f.version("other", &[("known/b", "b")]);
    for content in ["first", "second", "third"] {
        let _ = std::fs::remove_file(f.file("known/b"));
        std::fs::write(f.file("known/a"), content).unwrap();
        let there = f.version(content, &[("known/a", content)]);
        f.write(&empty, &there).unwrap();
    }
    let mut kept = f.trashed();
    kept.sort();
    assert_eq!(kept, ["first", "second", "third"]);
}

/// A new PC: there were no saves, so after a failed load there are none again, not a half of the
/// version that the next look would take for this PC's own state.
#[test]
fn a_failed_load_where_no_saves_were_leaves_no_part_of_the_version() {
    let f = Fixture::new();
    let new = f.version("new", &[("known/a", "new a"), ("known/b", "new b")]);
    // Something is in the way of the second file.
    std::fs::create_dir_all(f.file("known/b/in the way")).unwrap();
    let disk = Disk {
        dirs: &f.dirs,
        scanner: &f.scanner,
        prefix: None,
    };
    let before = Before {
        content_hash: None,
        version: None,
        package: &|_| unreachable!("there is nothing to put back"),
    };
    let package = Package {
        meta: &new.0,
        blob: &new.1,
    };
    let failed = write_or_roll_back(disk, package, &before, || {
        locks::write_turn(&f.dirs, "G", locks::WRITE_WAIT)
    });
    assert!(failed.is_err());
    assert_eq!(f.read("known/a"), None);
    assert!(!f.staged());
}

/// Saves deep in a Wine prefix: the whole path is longer than a file name can be.
#[test]
fn a_file_with_a_path_longer_than_a_file_name_goes_to_the_trash() {
    let f = Fixture::new();
    let deep = format!(
        "known/{0}/{0}/{0}/{0}/old",
        "a folder with a long name, as games make them, a".repeat(2)
    );
    std::fs::create_dir_all(f.file(&deep).parent().unwrap()).unwrap();
    std::fs::write(f.file(&deep), "old").unwrap();
    let old = f.version("old", &[(&deep, "old")]);
    let new = f.version("new", &[("known/a", "new")]);
    f.write(&new, &old).unwrap();
    assert_eq!(f.read("known/a").as_deref(), Some("new"));
    assert_eq!(f.read(&deep), None);
    assert_eq!(f.trashed(), ["old"]);
}

/// Without a state from before there is nothing to put back: what the failed write brought
/// does not stay as if it were a save of this PC.
#[test]
fn a_first_load_that_fails_leaves_no_files() {
    let f = Fixture::new();
    let new = f.version("new", &[("known/a", "a"), ("unseen/b", "b")]);
    let disk = Disk {
        dirs: &f.dirs,
        scanner: &f.scanner,
        prefix: None,
    };
    let before = Before {
        content_hash: None,
        version: None,
        package: &|_| unreachable!(),
    };
    let package = Package {
        meta: &new.0,
        blob: &new.1,
    };
    let turn = || locks::write_turn(&f.dirs, "G", locks::WRITE_WAIT);
    assert!(write_or_roll_back(disk, package, &before, turn).is_err());
    assert_eq!((f.read("known/a"), f.read("unseen/b")), (None, None));
    assert_eq!(f.trashed().len(), 2);
    assert!(journal::games(&f.dirs).is_empty(), "nothing is left to settle");
}

/// Games list their saves by time, and some take the newest one on their own.
#[test]
fn a_loaded_file_has_the_time_it_was_played() {
    let f = Fixture::new();
    let played = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    let old = f.version("old", &[("known/a", "old")]);
    std::fs::write(f.file("known/a"), "old").unwrap();
    let source = f.dir.path().join("source");
    std::fs::write(&source, "new").unwrap();
    let file = std::fs::File::options().write(true).open(&source).unwrap();
    file.set_modified(played).unwrap();
    let (mut meta, blob) = f.version("new", &[("known/a", "new")]);
    let packed = [Source {
        portable: "<home>/known/a".into(),
        path: source,
    }];
    meta.blob_sha256 = pack::pack(&packed, &blob).unwrap().blob_sha256;
    f.write(&(meta, blob), &old).unwrap();
    let there = std::fs::metadata(f.file("known/a")).unwrap();
    assert_eq!(there.modified().unwrap(), played);
}

#[test]
fn a_version_whose_list_does_not_match_its_hash_is_not_written() {
    let f = Fixture::new();
    let old = f.version("old", &[("known/a", "old")]);
    let mut new = f.version("new", &[("known/a", "new")]);
    new.0.content_hash = "0".repeat(64);
    std::fs::write(f.file("known/a"), "old").unwrap();
    let refused = f.write(&new, &old).unwrap_err().to_string();
    assert!(refused.contains("nothing was written"), "{refused}");
    assert!(crate::journal::read(&f.dirs, "G").unwrap().is_none());
    assert_eq!(f.read("known/a").as_deref(), Some("old"));
    assert!(!f.staged());
}
