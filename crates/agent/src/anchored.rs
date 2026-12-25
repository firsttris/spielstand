//! Portable paths on this device, by the path a file was found under and by its real path.
//!
//! The home folder can have two names: Fedora Atomic (Silverblue, Kinoite, Bazzite) keeps the
//! homes in `/var/home` and links `/home` to it, so `$HOME` may say `/home/tristan` while Ludusavi
//! finds the saves under `/var/home/tristan`, or the other way round. Both are `<home>/…`, and a
//! `<home>/…` path is written through `$HOME`, which lands in the same folder.

use std::path::Path;

use spielstand_core::portable::{self, Anchors};

use crate::disk::real_path;

/// The anchors by their real paths.
fn real_anchors(anchors: &Anchors) -> Anchors {
    Anchors {
        home: real_path(&anchors.home),
        roots: anchors
            .roots
            .iter()
            .map(|(store, root)| (store.clone(), real_path(root)))
            .collect(),
        windows: anchors.windows.as_deref().map(real_path),
    }
}

fn is_anchored(portable: &str) -> bool {
    portable.starts_with('<')
}

/// The portable path of `path`. A path no anchor names as given is compared once more by real
/// paths, the file's and the anchors'; it stays absolute only if that finds no anchor either.
pub fn portable_path(path: &Path, anchors: &Anchors) -> String {
    let given = portable::to_portable(path, anchors);
    if is_anchored(&given) || anchors.home.as_os_str().is_empty() {
        return given;
    }
    let real = portable::to_portable(&real_path(path), &real_anchors(anchors));
    if is_anchored(&real) { real } else { given }
}

/// [`portable::is_allowed_target`], by the path given or by real paths: a version stored with
/// the real home written out (by an agent before this rule) is still written to that home.
pub fn is_allowed_target(path: &Path, anchors: &Anchors, prefix: Option<&Path>) -> bool {
    portable::is_allowed_target(path, anchors, prefix)
        || (!anchors.home.as_os_str().is_empty()
            && portable::is_allowed_target(
                &real_path(path),
                &real_anchors(anchors),
                prefix.map(real_path).as_deref(),
            ))
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// `/var/home/tristan` and `/home` → `/var/home`, as on Bazzite, under a temporary folder.
    struct Atomic {
        _dir: tempfile::TempDir,
        /// `<tmp>/var/home/tristan`, the real home.
        real: PathBuf,
        /// `<tmp>/home/tristan`, the home through the link.
        linked: PathBuf,
    }

    fn atomic() -> Atomic {
        let dir = tempfile::tempdir().unwrap();
        let root = real_path(dir.path());
        let real = root.join("var/home/tristan");
        std::fs::create_dir_all(real.join(".bs5")).unwrap();
        std::fs::write(real.join(".bs5/BS5Save_0.000"), "save").unwrap();
        std::os::unix::fs::symlink(root.join("var/home"), root.join("home")).unwrap();
        Atomic {
            linked: root.join("home/tristan"),
            real,
            _dir: dir,
        }
    }

    fn home(home: &Path) -> Anchors {
        Anchors {
            home: home.to_path_buf(),
            roots: vec![],
            windows: None,
        }
    }

    #[test]
    fn a_save_found_by_the_real_home_is_home_when_home_is_the_link() {
        let a = atomic();
        let found = a.real.join(".bs5/BS5Save_0.000");
        assert_eq!(
            portable_path(&found, &home(&a.linked)),
            "<home>/.bs5/BS5Save_0.000"
        );
    }

    #[test]
    fn a_save_found_through_the_link_is_home_when_home_is_the_real_folder() {
        let a = atomic();
        let found = a.linked.join(".bs5/BS5Save_0.000");
        assert_eq!(portable_path(&found, &home(&a.real)), "<home>/.bs5/BS5Save_0.000");
        assert_eq!(
            portable_path(&a.real.join(".bs5/BS5Save_0.000"), &home(&a.real)),
            "<home>/.bs5/BS5Save_0.000"
        );
    }

    #[test]
    fn a_store_root_found_by_its_real_path_keeps_its_anchor() {
        let a = atomic();
        let steam = a.real.join(".local/share/Steam");
        std::fs::create_dir_all(steam.join("userdata")).unwrap();
        let anchors = Anchors {
            home: a.linked.clone(),
            roots: vec![("steam".into(), a.linked.join(".local/share/Steam"))],
            windows: None,
        };
        assert_eq!(
            portable_path(&steam.join("userdata/save"), &anchors),
            "<root:steam>/userdata/save"
        );
    }

    #[test]
    fn a_path_outside_every_anchor_stays_as_found() {
        let a = atomic();
        let other = a.real.parent().unwrap().join("other/x");
        assert_eq!(portable_path(&other, &home(&a.linked)), other.to_string_lossy());
    }

    #[test]
    fn home_comes_back_to_this_devices_home_and_may_be_written() {
        let a = atomic();
        for (home_dir, written_out) in [(&a.linked, &a.real), (&a.real, &a.linked)] {
            let anchors = home(home_dir);
            let target = portable::from_portable("<home>/.bs5/BS5Save_0.000", &anchors).unwrap();
            assert_eq!(target, home_dir.join(".bs5/BS5Save_0.000"));
            assert!(is_allowed_target(&target, &anchors, None));
            assert!(
                is_allowed_target(&written_out.join(".bs5/BS5Save_0.000"), &anchors, None),
                "the same folder by its other name"
            );
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "save");
        }
        let elsewhere = a.real.parent().unwrap().join("other/x");
        assert!(!is_allowed_target(&elsewhere, &home(&a.linked), None));
    }
}
