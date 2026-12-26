//! Names in a Wine prefix and on Windows mean the same file whatever their case: Wine takes the name
//! as given, else the one entry of the folder that differs only in case (`dlls/ntdll/unix/file.c`,
//! `find_file_in_dir`). So `My Games` from one PC is `my games` on another, and a prefix on Linux can
//! hold both, as two folders.

use std::{
    collections::{BTreeMap, HashMap},
    ffi::{OsStr, OsString},
    io,
    path::{Component, Components, Path, PathBuf},
};

use ludusavi::path::StrictPath;

use crate::{disk::real_path, lookup::is_absent};

fn lower(name: &OsStr) -> String {
    name.to_string_lossy().to_lowercase()
}

/// Why it is not said where a file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unknown {
    /// It could be each of these.
    Several(Vec<PathBuf>),
    /// It is in a folder the version has in these spellings, of which not all are here: the game would
    /// not read what the others hold.
    Twice(Vec<PathBuf>),
    /// This folder cannot be listed: taken for empty, it would get a second spelling.
    Unreadable(String),
}

type Spelled = Result<PathBuf, Unknown>;

/// The names in `dir`, sorted; none if it is not there.
fn names_in(dir: &Path) -> io::Result<Vec<OsString>> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if is_absent(&e) => return Ok(vec![]),
        entries => entries?,
    };
    let mut names = entries
        .map(|e| Ok(e?.file_name()))
        .collect::<io::Result<Vec<OsString>>>()?;
    names.sort();
    Ok(names)
}

/// Whether there is a file at `path` or somewhere below it.
fn holds_a_file(path: &Path) -> bool {
    let files = walkdir::WalkDir::new(path).follow_links(true).into_iter();
    files.flatten().any(|e| e.file_type().is_file())
}

/// How many of the names of `rest` lead on from `dir` to files, in any case.
fn reach(dir: &Path, rest: Components<'_>) -> usize {
    let mut rest = rest;
    let Some(next) = rest.next() else { return 0 };
    let wanted = lower(next.as_os_str());
    names_in(dir)
        .unwrap_or_default()
        .iter()
        .filter(|name| lower(name) == wanted)
        .map(|name| dir.join(name))
        .filter(|path| holds_a_file(path))
        .map(|path| 1 + reach(&path, rest.clone()))
        .max()
        .unwrap_or(0)
}

/// The game's saves, looked up when two folders are to be compared.
type Saves<'a> = &'a dyn Fn() -> io::Result<Vec<PathBuf>>;

/// How many of `saves` are in `folder`.
fn held_in(folder: &Path, saves: &[PathBuf]) -> usize {
    let folder = real_path(folder);
    saves
        .iter()
        .filter(|file| real_path(file).starts_with(&folder))
        .count()
}

type Below<'a> = Vec<(usize, Components<'a>)>;

/// Which of the entries `there` of `dir`, that differ in case only, is `name`: the one that has most
/// of what is looked for `below`, as a folder left behind empty is not the one in use; of several,
/// the one with the most saves (see `spelled_twice`), then the one spelled exactly so. The error has those it could be.
fn one_of(dir: &Path, name: &OsStr, there: &[&OsString], below: &Below<'_>, saves: Saves<'_>) -> Spelled {
    match there {
        [] => return Ok(dir.join(name)),
        [only] => return Ok(dir.join(only)),
        _ => {}
    }
    let measured: Vec<(usize, PathBuf)> = there
        .iter()
        .map(|name| dir.join(name))
        .map(|path| {
            let found = below
                .iter()
                .map(|(_, rest)| reach(&path, rest.clone()))
                .sum::<usize>();
            (usize::from(holds_a_file(&path)) + found, path)
        })
        .collect();
    let most = measured.iter().map(|(n, _)| *n).max();
    let best = measured.into_iter().filter(|(n, _)| Some(*n) == most);
    let mut best: Vec<PathBuf> = best.map(|(_, path)| path).collect();
    if best.len() > 1 {
        let saves = match saves() {
            Ok(saves) => saves,
            Err(e) => return Err(Unknown::Unreadable(format!("{}: {e}", dir.display()))),
        };
        let most = best.iter().map(|path| held_in(path, &saves)).max();
        best.retain(|path| Some(held_in(path, &saves)) == most);
    }
    let exact = dir.join(name);
    match best.len() {
        1 => Ok(best.remove(0)),
        _ if best.contains(&exact) => Ok(exact),
        _ => Err(Unknown::Several(best)),
    }
}

fn settle(dir: &Path, below: Below<'_>, saves: Saves<'_>, out: &mut [Spelled]) {
    let mut asked: BTreeMap<&OsStr, Below<'_>> = BTreeMap::new();
    for (i, mut rest) in below {
        match rest.next() {
            Some(name) => asked.entry(name.as_os_str()).or_default().push((i, rest)),
            None => out[i] = Ok(dir.to_path_buf()),
        }
    }
    if asked.is_empty() {
        return;
    }
    let names = match names_in(dir) {
        Ok(names) => names,
        Err(e) => return settle_unlisted(dir, &e, asked, saves, out),
    };
    let mut there: HashMap<String, Vec<&OsString>> = HashMap::new();
    for name in &names {
        there.entry(lower(name)).or_default().push(name);
    }
    let mut spellings: HashMap<String, Vec<&OsStr>> = HashMap::new();
    for name in asked.keys() {
        spellings.entry(lower(name)).or_default().push(name);
    }
    for (name, below) in asked {
        let folded = lower(name);
        let here = there.get(&folded).map_or(&[] as &[_], Vec::as_slice);
        let is_folder = below.iter().any(|(_, rest)| rest.clone().next().is_some());
        // The version itself has both spellings, as two folders or files: so they stay, unless the
        // game has one folder here.
        let at = match spellings[&folded].as_slice() {
            [_] => one_of(dir, name, here, &below, saves),
            both if is_folder && !here.is_empty() && !both.iter().all(|s| here.iter().any(|h| h == s)) => {
                Err(Unknown::Twice(both.iter().map(|s| dir.join(s)).collect()))
            }
            _ => Ok(dir.join(name)),
        };
        match at {
            Ok(at) => settle(&at, below, saves, out),
            Err(unknown) => below.iter().for_each(|(i, _)| out[*i] = Err(unknown.clone())),
        }
    }
}

/// [`settle`] for a `dir` that cannot be listed: what is there spelled exactly so is certain.
fn settle_unlisted(
    dir: &Path,
    e: &io::Error,
    asked: BTreeMap<&OsStr, Below<'_>>,
    saves: Saves<'_>,
    out: &mut [Spelled],
) {
    for (name, below) in asked {
        let exact = dir.join(name);
        match e.kind() == io::ErrorKind::PermissionDenied && exact.exists() {
            true => settle(&exact, below, saves, out),
            false => below.iter().for_each(|(i, _)| {
                out[*i] = Err(Unknown::Unreadable(format!("{}: {e}", dir.display())));
            }),
        }
    }
}

/// `paths`, the ones below `base` as they are spelled on the disk; what is not there yet stays as
/// given. Settled together: names that differ only in case among them are different files. An error
/// says why the place of a path is not known.
pub(crate) fn on_disk(base: &Path, paths: &[PathBuf], saves: Saves<'_>) -> Vec<Spelled> {
    let mut out: Vec<Spelled> = paths.iter().cloned().map(Ok).collect();
    let is_plain = |rest: &Path| rest.components().all(|c| matches!(c, Component::Normal(_)));
    let below = paths.iter().enumerate().filter_map(|(i, path)| {
        let rest = path.strip_prefix(base).ok().filter(|rest| is_plain(rest))?;
        Some((i, rest.components()))
    });
    settle(base, below.collect(), saves, &mut out);
    out
}

/// Where a pattern goes into a Wine prefix.
fn is_drive(part: &str) -> bool {
    part.starts_with("drive_")
}

fn step(dir: &Path, part: &str) -> Vec<io::Result<PathBuf>> {
    let is_wildcard = part.contains(['*', '?', '[', ']']);
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if is_absent(&e) => return vec![],
        // A folder that may be entered but not listed.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied && !is_wildcard => {
            let named = dir.join(part);
            return match std::fs::metadata(&named) {
                Ok(_) => vec![Ok(named)],
                Err(e) if is_absent(&e) => vec![],
                Err(e) => vec![Err(e)],
            };
        }
        Err(e) => return vec![Err(io::Error::new(e.kind(), format!("{}: {e}", dir.display())))],
    };
    if is_wildcard {
        let pattern = format!("{}/{part}", StrictPath::from(dir).globbable());
        let found = StrictPath::new(pattern).glob_case_sensitive(false);
        return found.iter().map(|p| Ok(as_given(p))).collect();
    }
    let wanted = part.to_lowercase();
    let named = entries.flatten().filter(|e| lower(&e.file_name()) == wanted);
    named.map(|e| Ok(e.path())).collect()
}

/// What `pattern` matches in a Wine prefix, in every spelling: Ludusavi's glob looks for another
/// one only where the spelling given is not there (`globetter`, `fill_todo`). `None`: the pattern
/// does not go into a prefix, or in a way only the glob understands.
fn glob(pattern: &str) -> Option<Vec<io::Result<PathBuf>>> {
    let parts: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
    let at = parts
        .iter()
        .position(|part| is_drive(part))
        .filter(|at| *at > 0)?;
    let odd = |part: &&str| part.is_empty() || part.contains("**") || [".", ".."].contains(part);
    if !cfg!(unix) || parts[at..].iter().any(odd) {
        return None;
    }
    let prefixes = StrictPath::new(parts[..at].join("/")).glob_case_sensitive(false);
    let start = prefixes.iter().map(|p| Ok(PathBuf::from(p.render()))).collect();
    let found = parts[at..]
        .iter()
        .fold(start, |dirs: Vec<io::Result<PathBuf>>, part| {
            let next = dirs.into_iter().flat_map(|dir| match dir {
                Ok(dir) => step(&dir, part),
                e => vec![e],
            });
            next.collect()
        });
    Some(found)
}

/// The path without the links in it resolved, unlike `StrictPath::as_std_path_buf`.
pub(crate) fn as_given(path: &StrictPath) -> PathBuf {
    PathBuf::from(path.render())
}

/// What `pattern` matches; `case_sensitive` as in Ludusavi's `parse_paths`, `None`: as the system.
pub(crate) fn matches(pattern: &StrictPath, case_sensitive: Option<bool>) -> Vec<io::Result<PathBuf>> {
    let found = match case_sensitive {
        None => pattern.glob(),
        Some(true) => pattern.glob_case_sensitive(true),
        Some(false) => match glob(&pattern.render()) {
            Some(every_spelling) => return every_spelling,
            None => pattern.glob_case_sensitive(false),
        },
    };
    found.iter().map(|p| Ok(as_given(p))).collect()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// A folder with these files, and empty folders for names that end in `/`.
    fn disk(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            match file.ends_with('/') {
                true => std::fs::create_dir_all(path).unwrap(),
                false => {
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, file).unwrap();
                }
            }
        }
        dir
    }

    /// Where `wanted` go on a disk with `files`; `?` where that is not clear.
    fn on(files: &[&str], wanted: &[&str]) -> Vec<String> {
        let dir = disk(files);
        let paths: Vec<PathBuf> = wanted.iter().map(|w| dir.path().join(w)).collect();
        let found = on_disk(dir.path(), &paths, &|| Ok(vec![])).into_iter();
        let below = |p: PathBuf| p.strip_prefix(dir.path()).unwrap().display().to_string();
        found.map(|p| p.map_or("?".into(), below)).collect()
    }

    #[test]
    fn a_name_is_spelled_as_on_the_disk() {
        for (files, wanted, expected) in [
            (vec![], "My Games/G/a", "My Games/G/a"),
            (vec!["my games/G/b"], "My Games/G/a", "my games/G/a"),
            (vec!["my games/g/A"], "My Games/G/a", "my games/g/A"),
            (vec!["GRÖSSE/x"], "Größe/a", "Größe/a"),
            (vec!["ÖL/x"], "Öl/a", "ÖL/a"),
            // Two folders: the one with the file, with more of the way to it, then the exact one.
            (
                vec!["My Games/G/", "my games/G/a"],
                "My Games/G/a",
                "my games/G/a",
            ),
            (
                vec!["My Games/H/x", "my games/G/b"],
                "My Games/G/a",
                "my games/G/a",
            ),
            (
                vec!["My Games/G/a", "my games/G/a"],
                "My Games/G/a",
                "My Games/G/a",
            ),
            (vec!["MY GAMES/G/a", "my games/G/a"], "My Games/G/a", "?"),
        ] {
            assert_eq!(on(&files, &[wanted]), [expected], "{files:?} {wanted}");
        }
    }

    /// A version made on a PC that has both folders: they stay two, unless this one has one.
    #[test]
    fn two_spellings_in_one_version_are_two_files() {
        let both = ["My Games/G/a", "my games/G/a"];
        for here in [vec![], both.to_vec()] {
            assert_eq!(on(&here, &both), both, "{here:?}");
        }
        // The game has one of them here, and goes on in that.
        for here in [vec!["my games/G/b"], vec!["MY GAMES/G/a"]] {
            assert_eq!(on(&here, &both), ["?", "?"], "{here:?}");
        }
        assert_eq!(on(&["g/A"], &["G/a", "G/A"]), ["g/a", "g/A"]);
    }

    /// The error is given, as root, which may run the tests, can list any folder.
    #[test]
    fn a_folder_that_cannot_be_listed_is_not_taken_for_empty() {
        let dir = disk(&["my games/G/a"]);
        let refused = io::Error::from(io::ErrorKind::PermissionDenied);
        let unlisted = |folder: &str| {
            let mut out: Vec<Spelled> = vec![Ok(dir.path().join("My Games/G/a"))];
            let rest = Path::new("G/a").components();
            let asked = BTreeMap::from([(OsStr::new(folder), vec![(0, rest)])]);
            settle_unlisted(dir.path(), &refused, asked, &|| Ok(vec![]), &mut out);
            out.remove(0)
        };
        assert!(matches!(unlisted("My Games"), Err(Unknown::Unreadable(_))));
        assert_eq!(unlisted("my games"), Ok(dir.path().join("my games/G/a")));
    }

    #[test]
    fn what_climbs_or_lies_elsewhere_stays_as_given() {
        let dir = disk(&["x/a"]);
        let paths = [dir.path().join("X/../../a"), PathBuf::from("/elsewhere/X")];
        assert_eq!(on_disk(dir.path(), &paths, &|| Ok(vec![])), paths.map(Ok));
    }

    #[test]
    fn a_glob_in_a_prefix_finds_every_spelling() {
        let dir = disk(&[
            "p/drive_c/users/t/Documents/My Games/G/1.sav",
            "p/drive_c/users/t/Documents/my games/g/2.sav",
            "p/drive_c/users/t/Documents/Other/3.sav",
        ]);
        let glob = |pattern: &str| {
            let found = glob(&format!("{}/{pattern}", dir.path().display()));
            let mut names: Vec<String> = found?
                .into_iter()
                .map(|p| p.unwrap().file_name().unwrap().to_string_lossy().into())
                .collect();
            names.sort();
            Some(names)
        };
        let both = Some(vec!["1.sav".to_string(), "2.sav".into()]);
        assert_eq!(glob("p/drive_c/users/*/Documents/My Games/G/*.SAV"), both);
        assert_eq!(glob("p/drive_*/users/*/documents/my games/G/?.sav"), both);
        assert_eq!(glob("p/drive_c/users/*/Nothing/x"), Some(vec![]));
        for left_to_ludusavi in ["p/x", "p/drive_c/**/x", "p/drive_c/../x"] {
            assert_eq!(glob(left_to_ludusavi), None, "{left_to_ludusavi}");
        }
    }
}
