//! Which of a scan's globs can match anything. Ludusavi's glob (`StrictPath::glob_case_sensitive`
//! in `src/path.rs`, through `globetter`) walks every path component by component from `/`; over a
//! manifest of 20,000 games that lists the same folders (`steamapps/compatdata`, `userdata`, the
//! home folder) tens of thousands of times. Here every folder is listed at most once per scan, and
//! a glob is only handed to Ludusavi when every folder it names on the way exists.
//!
//! Never narrower than the glob: a name is compared without regard to case (`globetter`'s
//! `fill_todo` compares literal names exactly or, case-insensitively, by `to_lowercase`), a
//! wildcard component matches every entry, a name not in the listing is still looked up directly
//! where the file system might hide it (see `lookup_directly`), and anything not understood (a
//! relative path, `**`, `..`, a folder that cannot be listed) keeps the glob.

use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// Beyond this many folders matched on the way, the glob is left to Ludusavi.
const MAX_WIDTH: usize = 256;

struct Entry {
    name: OsString,
    lower: String,
    /// Known not to be a folder (a symbolic link may lead to one, so it counts as unknown).
    file: bool,
}

#[derive(Clone)]
enum Listing {
    /// A folder that is not there, or is no folder, has no entries.
    Entries(Arc<Listed>),
    Unclear,
}

struct Listed {
    entries: Vec<Entry>,
}

/// The folders listed during one scan. Only for one pass: what it holds goes stale.
#[derive(Default)]
pub struct Listings {
    dirs: Mutex<HashMap<PathBuf, Listing>>,
    looked_up: Mutex<HashMap<PathBuf, bool>>,
    /// The folders a glob's leading components lead to, by those components.
    reached: Mutex<HashMap<String, Reach>>,
}

/// Where the leading components of a glob lead.
#[derive(Clone)]
enum Reach {
    /// Somewhere this does not follow: leave it to the glob.
    Unclear,
    /// These folders (none: the glob matches nothing).
    Dirs(Arc<Vec<PathBuf>>),
}

fn list(dir: &Path) -> Listing {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Listing::Entries(Arc::new(Listed { entries: vec![] }));
        }
        Err(_) => return Listing::Unclear,
    };
    let mut listed = vec![];
    for entry in entries {
        let Ok(entry) = entry else {
            return Listing::Unclear;
        };
        let name = entry.file_name();
        let file = entry.file_type().is_ok_and(|t| !t.is_dir() && !t.is_symlink());
        listed.push(Entry {
            lower: name.to_string_lossy().to_lowercase(),
            name,
            file,
        });
    }
    Listing::Entries(Arc::new(Listed { entries: listed }))
}

/// A component without the glob's special characters (`globetter`'s `Pattern`: `?`, `*`, `[`,
/// `]`); a backslash is left to Ludusavi too.
fn is_literal(part: &str) -> bool {
    !part.contains(['*', '?', '[', ']', '\\'])
}

/// `C:`, where a path begins on Windows. On Linux that is a name like any other in a path relative
/// to nothing known here.
pub fn is_drive(part: &str) -> bool {
    cfg!(windows) && matches!(part.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

impl Listings {
    fn listing(&self, dir: &Path) -> Listing {
        if let Some(listing) = self.dirs.lock().unwrap().get(dir) {
            return listing.clone();
        }
        let listing = list(dir);
        self.dirs
            .lock()
            .unwrap()
            .insert(dir.to_path_buf(), listing.clone());
        listing
    }

    /// Whether `path` exists although its listing does not show it: a name spelled differently
    /// on a case-folding file system, or a folder mounted on demand (autofs) that `readdir` does
    /// not show. The glob looks literal names up directly (`fill_todo`), so this does too.
    fn lookup_directly(&self, path: PathBuf) -> bool {
        if let Some(found) = self.looked_up.lock().unwrap().get(&path) {
            return *found;
        }
        let found = std::fs::metadata(&path).is_ok();
        self.looked_up.lock().unwrap().insert(path, found);
        found
    }

    /// The entries of the folders `from` that component `part` matches; `last` when nothing
    /// follows it, so files count too.
    fn step(&self, from: &[PathBuf], part: &str, last: bool) -> Reach {
        if part.is_empty() || part == "." || part == ".." || part.contains("**") {
            return Reach::Unclear;
        }
        let mut next = vec![];
        for dir in from {
            let Listing::Entries(listed) = self.listing(dir) else {
                return Reach::Unclear;
            };
            if is_literal(part) {
                let wanted = part.to_lowercase();
                let before = next.len();
                next.extend(
                    listed
                        .entries
                        .iter()
                        .filter(|e| e.lower == wanted)
                        .map(|e| dir.join(&e.name)),
                );
                if next.len() == before && self.lookup_directly(dir.join(part)) {
                    next.push(dir.join(part));
                }
            } else {
                next.extend(
                    listed
                        .entries
                        .iter()
                        .filter(|e| last || !e.file)
                        .map(|e| dir.join(&e.name)),
                );
            }
            if next.len() > MAX_WIDTH {
                return Reach::Unclear;
            }
        }
        Reach::Dirs(Arc::new(next))
    }

    /// Where the folders `path` names lead (`""` is `/`, `C:` the root of that drive).
    fn reach(&self, path: &str) -> Reach {
        if path.is_empty() {
            return Reach::Dirs(Arc::new(vec![PathBuf::from("/")]));
        }
        if is_drive(path) {
            return Reach::Dirs(Arc::new(vec![PathBuf::from(format!("{path}/"))]));
        }
        if let Some(reach) = self.reached.lock().unwrap().get(path) {
            return reach.clone();
        }
        let (parent, part) = path.rsplit_once('/').unwrap_or(("", path));
        let reach = match self.reach(parent) {
            Reach::Dirs(dirs) if dirs.is_empty() => Reach::Dirs(dirs),
            Reach::Dirs(dirs) => self.step(&dirs, part, false),
            Reach::Unclear => Reach::Unclear,
        };
        self.reached
            .lock()
            .unwrap()
            .insert(path.to_string(), reach.clone());
        reach
    }

    /// Whether the glob `pattern` (as Ludusavi renders it) may match anything; `false` only if
    /// it certainly matches nothing.
    pub fn may_match(&self, pattern: &str) -> bool {
        let on_a_drive = pattern.split('/').next().is_some_and(is_drive);
        let Some(rest) = pattern.strip_prefix('/').or(on_a_drive.then_some(pattern)) else {
            return true;
        };
        // `globetter` splits with `split_terminator`: one trailing separator adds no component.
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        let (parent, last) = rest.rsplit_once('/').unwrap_or(("", rest));
        match self.reach(parent) {
            Reach::Unclear => true,
            Reach::Dirs(dirs) if dirs.is_empty() => false,
            Reach::Dirs(dirs) => match self.step(&dirs, last, true) {
                Reach::Unclear => true,
                Reach::Dirs(found) => !found.is_empty(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glob(dir: &Path, rest: &str) -> String {
        // Ludusavi renders `/` on every system.
        format!("{}/{rest}", dir.display()).replace('\\', "/")
    }

    #[test]
    fn a_glob_through_folders_that_exist_may_match_in_any_case() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("compatdata/10/pfx/drive_c/users/steamuser/appdata")).unwrap();
        std::fs::write(dir.join("compatdata/10/pfx/system.reg"), "").unwrap();
        let listings = Listings::default();
        for (rest, may) in [
            ("compatdata/10/pfx/drive_c/users/steamuser/AppData", true),
            ("compatdata/10/pfx/drive_c/users/*/AppData/Roaming/X", false),
            ("compatdata/10/pfx/*.reg", true),
            ("compatdata/10/pfx/*.reg/x", false),
            ("compatdata/20/pfx/drive_c", false),
            ("compatdata/1[0]/pfx", true),
            ("compatdata/10/", true),
            ("**/system.reg", true),
            ("compatdata/../compatdata/20", true),
        ] {
            assert_eq!(listings.may_match(&glob(dir, rest)), may, "{rest}");
        }
        assert!(listings.may_match("relative/path"));
        assert!(listings.may_match("C:/Windows"));
    }

    #[test]
    fn a_folder_made_during_a_scan_is_still_found() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("compatdata");
        std::fs::create_dir_all(dir.join("10")).unwrap();
        let listings = Listings::default();
        assert!(!listings.may_match(&glob(&dir, "20/pfx")));
        // Not in the listing taken before; looked up directly, like the glob does.
        std::fs::create_dir_all(dir.join("30/pfx")).unwrap();
        assert!(listings.may_match(&glob(&dir, "30/pfx")));
    }

    #[test]
    fn a_name_the_listing_does_not_show_is_looked_up_directly() {
        let tmp = tempfile::tempdir().unwrap();
        let listings = Listings::default();
        let pattern = glob(tmp.path(), "hidden/save");
        // As on a folder whose listing does not show what is mounted on demand (autofs).
        listings.dirs.lock().unwrap().insert(
            tmp.path().to_path_buf(),
            Listing::Entries(Arc::new(Listed { entries: vec![] })),
        );
        std::fs::create_dir_all(tmp.path().join("hidden/save")).unwrap();
        assert!(listings.may_match(&pattern));
    }
}
