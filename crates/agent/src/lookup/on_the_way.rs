//! What a lookup cannot see: folders that are there but cannot be read, and names that are not valid
//! Unicode, which Ludusavi's paths (text) and `globetter` (`fill_todo` in its `lib.rs` skips them)
//! cannot name. What is in them is not gone, so each is an error.

use std::{
    fmt, io,
    path::{Path, PathBuf},
};

use ludusavi::path::StrictPath;

use crate::say;

/// A file or folder whose name is not valid Unicode, as it can be shown.
#[derive(Debug)]
pub struct OddName(String);

impl fmt::Display for OddName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&say!(
            "der Name von {} ist kein gültiges UTF-8 und kann so nicht gesichert werden; benenne es um",
            "the name of {} is not valid UTF-8 and cannot be backed up like that; rename it",
            self.0
        ))
    }
}

impl std::error::Error for OddName {}

impl OddName {
    /// The error for `path`, if its name is one.
    pub(super) fn of(path: &Path) -> Option<io::Error> {
        let odd = path.to_str().is_none();
        odd.then(|| io::Error::new(io::ErrorKind::InvalidData, Self(path.to_string_lossy().into())))
    }

    pub fn is_in(e: &io::Error) -> bool {
        e.get_ref().is_some_and(|inner| inner.is::<Self>())
    }
}

/// Links in a circle (`std`'s kind for it is not stable).
#[cfg(unix)]
const LINK_LOOP: i32 = libc::ELOOP;
#[cfg(windows)]
const LINK_LOOP: i32 = windows_sys::Win32::Foundation::ERROR_CANT_RESOLVE_FILENAME as i32;

/// Whether `e` says that there is nothing at a path, or that there cannot be. Any other error (no
/// permission, a drive that fails, a network folder that is gone) says nothing about what is there.
fn is_absent(e: &io::Error) -> bool {
    use io::ErrorKind::{InvalidFilename, InvalidInput, NotADirectory, NotFound};
    matches!(
        e.kind(),
        NotFound | NotADirectory | InvalidFilename | InvalidInput
    ) || e.raw_os_error() == Some(LINK_LOOP)
}

/// The error for a folder that is there but cannot be read; not for one that went meanwhile, a link
/// to nothing or links in a circle.
pub(super) fn unreadable(e: walkdir::Error) -> Option<io::Error> {
    let cause = e.io_error()?;
    let kind = cause.kind();
    (!is_absent(cause)).then(|| io::Error::new(kind, e))
}

fn is_wildcard(part: &str) -> bool {
    part.contains(['*', '?', '['])
}

/// Whether `name` fits the wildcards of `part`; more than the glob for a part with `[`.
fn fits(part: &[char], name: &[char]) -> bool {
    match (part, name) {
        ([], _) => name.is_empty(),
        (['[', ..], _) => true,
        (['*', rest @ ..], _) => (0..=name.len()).any(|n| fits(rest, &name[n..])),
        (['?', rest @ ..], [_, after @ ..]) => fits(rest, after),
        ([c, rest @ ..], [n, after @ ..]) => c == n && fits(rest, after),
        _ => false,
    }
}

/// The first entry of `folder` that `part` matches, holds `below` and has a name the glob leaves
/// out. An error when the folder cannot be read.
fn odd_entry(folder: &Path, part: &str, below: &Path, case_sensitive: bool) -> io::Result<Option<PathBuf>> {
    let letters = |text: &str| -> Vec<char> {
        match case_sensitive {
            true => text.chars().collect(),
            false => text.to_lowercase().chars().collect(),
        }
    };
    let part = letters(part);
    for entry in std::fs::read_dir(folder)? {
        let name = entry?.file_name();
        if name.to_str().is_none() && fits(&part, &letters(&name.to_string_lossy())) {
            let mut found = folder.join(name);
            // Not with nothing below: a separator after a file's name is an error.
            found.extend(below);
            if std::fs::metadata(&found).is_ok() {
                return Ok(Some(found));
            }
        }
    }
    Ok(None)
}

/// The error for what the glob `pattern` leaves out without a word: a folder on the way that cannot
/// be read, or a match with an odd name, unless it `is_excluded`. Looked at are the folders a
/// wildcard has to list, and the names after it.
pub(super) fn left_out(
    pattern: &str,
    case_sensitive: bool,
    is_excluded: impl Fn(&Path) -> bool,
) -> Option<io::Error> {
    let parts: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
    let wildcards = (1..parts.len()).filter(|i| is_wildcard(parts[*i]));
    let ends: Vec<usize> = wildcards.chain([parts.len()]).collect();
    let mut from = 0;
    for (i, &end) in ends.iter().enumerate() {
        let folders = match from {
            // `/`, or a drive (`C:/`)
            0 => vec![PathBuf::from(format!("{}/", parts[0]))],
            _ => StrictPath::new(parts[..=from].join("/"))
                .glob_case_sensitive(case_sensitive)
                .iter()
                .filter_map(|p| p.as_std_path_buf().ok())
                .collect(),
        };
        let below: PathBuf = parts[from + 1..end].iter().collect();
        for folder in folders {
            // A drive's own folder, only for root; no saves are in it.
            if folder.ends_with("lost+found") {
                continue;
            }
            let folder = folder.join(&below);
            let looked = match ends.get(i + 1) {
                Some(&next) => {
                    let after: PathBuf = parts[end + 1..next].iter().collect();
                    odd_entry(&folder, parts[end], &after, case_sensitive)
                }
                None => std::fs::metadata(&folder).map(|_| None),
            };
            match looked {
                Ok(Some(odd)) if !is_excluded(&odd) => return OddName::of(&odd),
                Err(e) if !is_absent(&e) => {
                    return Some(io::Error::new(e.kind(), format!("{}: {e}", folder.display())));
                }
                _ => {}
            }
        }
        from = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn only_what_says_that_nothing_is_there_counts_as_absent() {
        let is_absent = |code| is_absent(&io::Error::from_raw_os_error(code));
        for code in [libc::ENOENT, libc::ENOTDIR, libc::ELOOP, libc::ENAMETOOLONG] {
            assert!(is_absent(code), "{code}");
        }
        for code in [
            libc::EACCES,
            libc::EPERM,
            libc::EIO,
            libc::ESTALE,
            libc::ENOTCONN,
            libc::ETIMEDOUT,
            libc::EHOSTDOWN,
            libc::ENODEV,
            libc::EMFILE,
        ] {
            assert!(!is_absent(code), "{code}");
        }
    }

    #[test]
    fn a_name_fits_the_wildcards_of_a_glob() {
        let fits = |part: &str, name: &str| {
            let letters = |text: &str| text.chars().collect::<Vec<char>>();
            fits(&letters(part), &letters(name))
        };
        for (part, name) in [("*", "a"), ("*.sav", "ä.sav"), ("s?ot*", "slot1"), ("[ab]", "a")] {
            assert!(fits(part, name), "{part} {name}");
        }
        for (part, name) in [("*.sav", "a.bak"), ("s?ot", "sot"), ("a*", "ba")] {
            assert!(!fits(part, name), "{part} {name}");
        }
    }
}
