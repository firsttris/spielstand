//! A load that stops at any point, and what is made of it.

use super::*;

/// What a file held before, and what the version has there; the third: is that in a version?
type File = (&'static str, Option<&'static str>, Option<&'static str>, bool);

/// One of each kind: replaced, only here, not in the version, new, and the same in both.
const FILES: [File; 5] = [
    ("a", Some("a old"), Some("a new"), true),
    ("b", Some("b in no version"), Some("b new"), false),
    ("sub/c", Some("c old"), None, true),
    ("d", None, Some("d new"), true),
    ("e", Some("e"), Some("e"), true),
];

struct Fixture {
    dir: tempfile::TempDir,
    changes: Vec<(Change, Seen)>,
    load: Load,
    package: PathBuf,
}

fn version(id: &str, files: Vec<spielstand_protocol::FileEntry>) -> VersionMeta {
    VersionMeta {
        id: id.into(),
        game: "G".into(),
        parent: None,
        device: "d".into(),
        created_at: Utc::now(),
        trigger: spielstand_protocol::Trigger::Manual,
        session_seconds: None,
        content_hash: String::new(),
        blob_sha256: String::new(),
        blob_size: 0,
        files,
        prefix: None,
        title: None,
        merged_from: None,
    }
}

impl Fixture {
    /// Everything planned and staged, nothing changed.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join("saves").join(name);
        std::fs::create_dir_all(at("sub")).unwrap();
        for (name, before, after, _) in FILES {
            if let Some(text) = before {
                std::fs::write(at(name), text).unwrap();
            }
            if let Some(text) = after {
                std::fs::write(staged_name(&at(name)), text).unwrap();
            }
        }
        let sources: Vec<Source> = FILES
            .iter()
            .filter(|(_, before, _, versioned)| before.is_some() && *versioned)
            .map(|(name, ..)| Source {
                portable: format!("<home>/{name}"),
                path: at(name),
            })
            .collect();
        let package = dir.path().join("previous");
        let previous = version("previous", pack::pack(&sources, &package).unwrap().files);
        let new: Vec<(PathBuf, String)> = FILES
            .iter()
            .filter_map(|(name, _, after, _)| Some((at(name), pack::sha256_hex((*after)?.as_bytes()))))
            .collect();
        let versioned = previous.files.iter().map(|f| f.sha256.clone()).collect();
        let trash = dir.path().join("trash/1");
        let changes = plan(&new, vec![at("sub/c")], &versioned, &trash).unwrap();
        let load = Load {
            version: version("new", vec![]),
            previous: Some(previous),
            targets: new.into_iter().map(|(place, _)| Place(place)).collect(),
            changes: changes.iter().map(|(c, _)| c.clone()).collect(),
            left: vec![],
            trash: Place(trash),
        };
        Self {
            dir,
            changes,
            load,
            package,
        }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().join("saves").join(name)
    }

    /// The first `n` changes are done; with `half`, the next one's file is in the trash already.
    fn stopped_after(n: usize, half: bool) -> Self {
        let f = Self::new();
        apply(&f.changes[..n]).unwrap();
        if half && let Some(kept) = f.changes.get(n).and_then(|(c, _)| c.kept.as_ref()) {
            move_file(&f.changes[n].0.place.0, &kept.0).unwrap();
        }
        f
    }

    fn files(&self) -> Vec<PathBuf> {
        ["a", "b", "sub/c", "d", "e", "f"]
            .iter()
            .map(|n| self.at(n))
            .filter(|p| p.exists())
            .collect()
    }

    fn judge(&self) -> Standing {
        judge(&self.load, &self.files()).unwrap()
    }

    fn roll_back(&self) -> anyhow::Result<()> {
        roll_back(&self.load, &|_| self.package.clone())
    }

    fn assert_as_before(&self) {
        for (name, before, ..) in FILES {
            let now = std::fs::read_to_string(self.at(name)).ok();
            assert_eq!(now.as_deref(), before, "{name}");
            assert!(!staged_name(&self.at(name)).exists(), "{name}: staged file");
        }
    }
}

/// Every point a load can stop at: after each change, and between the two halves of one.
fn stops() -> impl Iterator<Item = (usize, bool)> {
    (0..=FILES.len()).flat_map(|n| [(n, false), (n, true)])
}

#[test]
fn a_load_that_stopped_anywhere_is_recognised_and_undone() {
    for (n, half) in stops() {
        let f = Fixture::stopped_after(n, half);
        let expected = match (n, half) {
            (0, false) => Standing::Untouched,
            // The last file is the same in both.
            (n, _) if n >= FILES.len() - 1 => Standing::Whole,
            _ => Standing::Part,
        };
        assert_eq!(f.judge(), expected, "{n} {half}");
        f.roll_back().unwrap();
        f.assert_as_before();
        assert_eq!(f.judge(), Standing::Untouched, "{n} {half}");
    }
}

/// The new file goes to the trash when nothing was there before.
#[test]
fn what_a_load_brought_goes_to_the_trash_in_its_folders() {
    let f = Fixture::stopped_after(FILES.len(), false);
    let kept = in_trash(&f.load.trash.0, &f.at("sub/c"));
    assert!(kept.ends_with("saves/sub/c"));
    assert_eq!(std::fs::read_to_string(kept).unwrap(), "c old");
    f.roll_back().unwrap();
    let brought = in_trash(&f.load.trash.0, &f.at("d"));
    assert_eq!(std::fs::read_to_string(brought).unwrap(), "d new");
}

/// Undoing stops halfway as well: the rest is undone the next time.
#[test]
fn undoing_can_be_interrupted() {
    for done in 0..=FILES.len() {
        let f = Fixture::stopped_after(3, true);
        let part = Load {
            changes: f.load.changes[..done].to_vec(),
            ..f.load.clone()
        };
        roll_back(&part, &|_| f.package.clone()).unwrap();
        assert!(
            matches!(f.judge(), Standing::Part | Standing::Untouched),
            "{done}"
        );
        f.roll_back().unwrap();
        f.assert_as_before();
    }
}

/// Wherever the load stopped and whichever file was played on: it is not taken for the load's,
/// unless everything the version has arrived, and then what follows is the version's next state.
#[test]
fn a_save_played_on_since_is_never_part_of_the_load() {
    for (n, half) in stops().filter(|(n, half)| *n > 0 || *half) {
        for (name, ..) in FILES {
            let f = Fixture::stopped_after(n, half);
            std::fs::write(f.at(name), "played since").unwrap();
            assert_eq!(f.judge(), Standing::PlayedOn, "{n} {half} {name}");
        }
        let f = Fixture::stopped_after(n, half);
        std::fs::write(f.at("f"), "a new slot").unwrap();
        assert_ne!(f.judge(), Standing::Part, "{n} {half}: a new slot");
    }
}

#[test]
fn a_save_deleted_since_is_not_brought_back() {
    let f = Fixture::stopped_after(2, false);
    std::fs::remove_file(f.at("a")).unwrap();
    assert_eq!(f.judge(), Standing::PlayedOn);
}

#[test]
fn a_folder_that_is_not_there_now_is_waited_for() {
    let f = Fixture::stopped_after(2, false);
    std::fs::rename(f.at("sub"), f.at("elsewhere")).unwrap();
    assert_eq!(f.judge(), Standing::Away);
    std::fs::rename(f.at("elsewhere"), f.at("sub")).unwrap();
    assert_eq!(f.judge(), Standing::Part);
}

#[test]
fn a_file_that_changes_after_the_plan_is_not_touched() {
    let f = Fixture::new();
    std::fs::write(f.at("b"), "played since").unwrap();
    let e = apply(&f.changes).unwrap_err();
    assert_eq!(e.downcast_ref::<Refusal>(), Some(&Refusal::Changed));
    f.roll_back().unwrap();
    assert_eq!(std::fs::read_to_string(f.at("b")).unwrap(), "played since");
    assert_eq!(std::fs::read_to_string(f.at("a")).unwrap(), "a old");
    assert_eq!(std::fs::read_to_string(f.at("sub/c")).unwrap(), "c old");
}

/// Undoing does what it can, even where one file cannot be put back.
#[test]
fn what_cannot_be_put_back_does_not_keep_the_others_away() {
    let f = Fixture::stopped_after(FILES.len(), false);
    std::fs::remove_file(&f.package).unwrap();
    let e = f.roll_back().unwrap_err().to_string();
    let named = |name: &str| e.contains(&f.at(name).display().to_string());
    assert!(named("a") && !named("b"), "{e}");
    assert_eq!(std::fs::read_to_string(f.at("b")).unwrap(), "b in no version");
    assert_eq!(std::fs::read_to_string(f.at("sub/c")).unwrap(), "c old");
    assert_eq!(f.judge(), Standing::Part, "the rest waits");
}

#[test]
fn the_longest_names_can_be_staged() {
    for length in [1, 239, 240, 255] {
        let name = staged_name(Path::new(&format!("/x/{}", "n".repeat(length))));
        assert!(name.file_name().unwrap().len() <= LONGEST_NAME, "{length}");
        assert!(crate::disk::is_staging(&name));
    }
}

/// A profile folder that links to another disk, or a save that is a link itself.
#[cfg(unix)]
#[test]
fn a_linked_save_keeps_its_content_in_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("real"), "content").unwrap();
    std::os::unix::fs::symlink("real", dir.path().join("link")).unwrap();
    let kept = dir.path().join("trash/link");
    move_file(&dir.path().join("link"), &kept).unwrap();
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "content");
    assert!(!kept.is_symlink() && !dir.path().join("link").is_symlink());
}

/// Before the original is gone, the copy is there for good: its name and those of the new folders.
#[cfg(unix)]
#[test]
fn a_copy_in_the_trash_is_on_the_disk_before_the_original_goes() {
    use crate::flush::tests::SYNCED;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("real"), "content").unwrap();
    // A link is copied like a file from another file system.
    std::os::unix::fs::symlink("real", dir.path().join("link")).unwrap();
    SYNCED.take();
    move_file(&dir.path().join("link"), &dir.path().join("trash/saves/link")).unwrap();
    let synced = SYNCED.take();
    for folder in ["trash/saves", "trash", ""] {
        assert!(
            synced.contains(&dir.path().join(folder)),
            "{folder:?}: {synced:?}"
        );
    }
}

fn long_ago() -> std::time::SystemTime {
    std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000)
}

fn set_modified(path: &Path) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(long_ago()).unwrap();
}

fn modified(path: &Path) -> std::time::SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn a_file_that_is_the_same_in_both_is_not_replaced() {
    let f = Fixture::new();
    set_modified(&f.at("e"));
    let changes = plan(
        &[(f.at("e"), pack::sha256_hex(b"e"))],
        vec![],
        &BTreeSet::new(),
        &f.load.trash.0,
    )
    .unwrap();
    apply(&changes).unwrap();
    assert_eq!(modified(&f.at("e")), long_ago());
}

/// One content at several places comes back at each, with the time it had.
#[test]
fn what_comes_from_the_package_has_its_time_again() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    std::fs::write(&source, "old").unwrap();
    set_modified(&source);
    let named = |name: &str| Source {
        portable: format!("<home>/{name}"),
        path: source.clone(),
    };
    let package = dir.path().join("package");
    let previous = pack::pack(&[named("a"), named("b")], &package).unwrap();
    let old = Some(pack::sha256_hex(b"old"));
    let changes = ["a", "b"].map(|name| {
        std::fs::write(dir.path().join(name), "new").unwrap();
        Change {
            place: Place(dir.path().join(name)),
            before: old.clone(),
            after: Some(pack::sha256_hex(b"new")),
            kept: None,
        }
    });
    let load = Load {
        version: version("new", vec![]),
        previous: Some(version("previous", previous.files)),
        targets: vec![],
        changes: changes.to_vec(),
        left: vec![],
        trash: Place(dir.path().join("trash")),
    };
    roll_back(&load, &|_| package.clone()).unwrap();
    for name in ["a", "b"] {
        let place = dir.path().join(name);
        assert_eq!(std::fs::read_to_string(&place).unwrap(), "old");
        assert_eq!(modified(&place), long_ago(), "{name}");
    }
}

/// Two places had the same content, and the folder of one is not there now: the other gets it back.
#[test]
fn a_place_that_cannot_be_written_takes_nothing_from_another() {
    let places = ["one/x", "two/x"];
    for (gone, there) in [(0, 1), (1, 0)] {
        let f = Fixture::new();
        for place in places {
            std::fs::create_dir_all(f.at(place).parent().unwrap()).unwrap();
            std::fs::write(f.at(place), "the same").unwrap();
        }
        let sources = places.map(|name| Source {
            portable: format!("<home>/{name}"),
            path: f.at(name),
        });
        let package = f.dir.path().join("same");
        let previous = version("previous", pack::pack(&sources, &package).unwrap().files);
        let deleted = |name| Change {
            place: Place(f.at(name)),
            before: Some(pack::sha256_hex(b"the same")),
            after: None,
            kept: None,
        };
        let load = Load {
            changes: places.map(deleted).to_vec(),
            previous: Some(previous),
            ..f.load.clone()
        };
        std::fs::remove_dir_all(f.at(places[gone]).parent().unwrap()).unwrap();
        std::fs::remove_file(f.at(places[there])).unwrap();
        assert!(roll_back(&load, &|_| package.clone()).is_err(), "{gone}");
        let back = std::fs::read_to_string(f.at(places[there])).ok();
        assert_eq!(back.as_deref(), Some("the same"), "{gone} is gone");
    }
}
