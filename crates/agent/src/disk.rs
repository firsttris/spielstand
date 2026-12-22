//! Reading the disk into versions; `write` puts them back.
//!
//! Saves inside a Wine prefix are stored relative to the prefix (`<prefix>/drive_c/…`) and by
//! their real path: Proton and Laufzeit link `drive_c/users/<name>` to `steamuser`, so the same
//! file can be found twice; it counts once, under `steamuser`. Two real profiles with the same save
//! are two files for one place: the one a version is written to is the game's, so what is backed
//! up is what a load replaces.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};

use spielstand_core::{
    custom,
    pack::{self, Source},
    portable::{self, Anchors},
};
use spielstand_protocol::{FileEntry, GameProblem};

pub use crate::{
    snapshot::{UnstableSnapshot, snapshot},
    write::{targets, write},
};

use crate::{anchored, emulators, engine::Scanner, hashes::Hashes, prefixes, unclear::Unclear, write};

pub struct DiskState {
    pub sources: Vec<Source>,
    pub files: Vec<FileEntry>,
    /// `None` when the game has no saves on this disk.
    pub content_hash: Option<String>,
    /// The Wine prefix the saves are in, if they are in one.
    pub prefix: Option<PathBuf>,
}

/// The agent's own files next to a save while it writes: never part of a version.
pub(crate) const STAGING: &str = ".spielstand-new";

pub fn is_staging(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with(STAGING))
}

/// The save files of `game` now, without the agent's own staging files and never a file from
/// the folders that hold keys or passwords, whatever path named it. Once the game's own
/// prefix holds saves, saves in other prefixes are not the game's: an old prefix it moved out
/// of, or another install. They are neither backed up as the game's state nor touched.
pub(crate) fn save_files(scanner: &dyn Scanner, game: &str) -> io::Result<Vec<PathBuf>> {
    Ok(only_saves(scanner, game, scanner.save_files(game)?))
}

/// [`save_files`] with those in other prefixes, whether or not the game's own one has any now.
pub(crate) fn every_save_file(scanner: &dyn Scanner, game: &str) -> io::Result<Vec<PathBuf>> {
    Ok(without_own_and_protected(scanner, scanner.save_files(game)?))
}

fn without_own_and_protected(scanner: &dyn Scanner, mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    let home = scanner.anchors().home;
    files.retain(|f| {
        !is_staging(f)
            && !custom::is_protected_file(f, &home)
            && !custom::is_protected_file(&real_path(f), &real_path(&home))
    });
    files
}

fn only_saves(scanner: &dyn Scanner, game: &str, files: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut files = without_own_and_protected(scanner, files);
    if let Some(own) = scanner.own_prefix(game)
        && files.iter().any(|f| in_prefix(f, &own))
    {
        files.retain(|f| prefixes::prefix_of(f).is_none() || in_prefix(f, &own));
    }
    files
}

/// `file` lies in `prefix` (compared by real path: a prefix may be reached through a link).
pub(crate) fn in_prefix(file: &Path, prefix: &Path) -> bool {
    prefixes::prefix_of(file).is_some_and(|p| real_path(&p) == real_path(prefix))
}

/// The real path of `path`; for a file that does not exist yet, its folder's real path.
pub fn real_path(path: &Path) -> PathBuf {
    if let Ok(real) = std::fs::canonicalize(path) {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => real_path(dir).join(name),
        _ => path.to_path_buf(),
    }
}

/// The prefix most save files lie in.
fn main_prefix(files: &[PathBuf]) -> Option<PathBuf> {
    let mut counts: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for prefix in files.iter().filter_map(|f| prefixes::prefix_of(f)) {
        *counts.entry(prefix).or_default() += 1;
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(p, _)| p)
}

/// Where a save file's place is: a Switch title's save folder, or the Wine prefix most save
/// files lie in.
#[derive(Clone, Copy)]
enum Place<'a> {
    SaveDir(&'a Path),
    Prefix(&'a Path),
    None,
}

fn portable_of(path: &Path, place: Place<'_>, anchors: &Anchors) -> String {
    let found = match place {
        Place::SaveDir(dir) => portable::to_portable_in_save_dir(path, dir),
        Place::Prefix(prefix) => portable::to_portable_in_prefix(&real_path(path), &real_path(prefix)),
        Place::None => None,
    };
    found.unwrap_or_else(|| anchored::portable_path(path, anchors))
}

pub fn read(scanner: &dyn Scanner, game: &str) -> anyhow::Result<DiskState> {
    let Found { sources, prefix, .. } = fresh(scanner, game)?;
    state(sources, prefix, pack::describe)
}

/// [`read`], without reading again what has not changed since: for comparing the disk with a known
/// version. Not for what gets packed or was just written. `files` are the game's save files as
/// the scanner found them for deciding (`Scanner::save_files_for_deciding`).
pub fn read_changed(
    scanner: &dyn Scanner,
    game: &str,
    files: Vec<PathBuf>,
    hashes: &Hashes,
) -> anyhow::Result<DiskState> {
    let Found { sources, prefix, .. } = found(scanner, game, only_saves(scanner, game, files)).clear()?;
    state(sources, prefix, |s| hashes.describe(s))
}

fn state(
    sources: Vec<Source>,
    prefix: Option<PathBuf>,
    describe: impl Fn(&[Source]) -> std::io::Result<Vec<FileEntry>>,
) -> anyhow::Result<DiskState> {
    let files = describe(&sources)?;
    let content_hash = (!files.is_empty()).then(|| pack::content_hash(&files));
    Ok(DiskState {
        sources,
        files,
        content_hash,
        prefix,
    })
}

/// The save files of `game` as `read` sees them, without reading them.
pub struct Found {
    pub sources: Vec<Source>,
    /// The Wine prefix the saves are in, if they are in one.
    pub prefix: Option<PathBuf>,
    /// Why these may not be the game's saves, or not all of them.
    pub unclear: Option<GameProblem>,
}

impl Found {
    /// These, for what must not guess: an error ([`Unclear`]) when they are not clear.
    fn clear(self) -> Result<Self, Unclear> {
        match self.unclear {
            Some(problem) => Err(Unclear(problem)),
            None => Ok(self),
        }
    }
}

/// Where the saves of `game` are: each file once, with its portable path. For what needs only
/// the places (the folders to watch, the reports), which run often.
pub fn find(scanner: &dyn Scanner, game: &str) -> Found {
    found(
        scanner,
        game,
        only_saves(scanner, game, scanner.save_places(game)),
    )
}

/// Fresh discovery for captures; reporting's cached save places are insufficient here.
pub(crate) fn fresh(scanner: &dyn Scanner, game: &str) -> anyhow::Result<Found> {
    Ok(found(scanner, game, save_files(scanner, game)?).clear()?)
}

/// The prefix the game is assigned to is not there (a drive that is not mounted): what lies
/// elsewhere is not its save, and nothing replaces it there.
fn missing_prefix(scanner: &dyn Scanner, game: &str) -> Option<GameProblem> {
    let own = scanner.own_prefix(game)?;
    let missing = emulators::title_id(game).is_none() && !prefixes::is_wine_prefix(&own);
    missing.then(|| GameProblem::PlaceMissing {
        place: own.display().to_string(),
    })
}

fn same_content(a: &Path, b: &Path) -> bool {
    let [a, b] = [a, b].map(pack::sha256_file);
    a.is_ok_and(|a| b.is_ok_and(|b| a == b))
}

/// Every real file among `files` once, with its portable path, and the prefix they are in.
pub(crate) fn sources_of(
    scanner: &dyn Scanner,
    game: &str,
    files: Vec<PathBuf>,
) -> (Vec<Source>, Option<PathBuf>) {
    let anchors = scanner.anchors();
    let save_dir = scanner.emulator_place(game).and_then(Result::ok).map(|p| p.dir);
    let prefix = save_dir.clone().or_else(|| main_prefix(&files));
    let place = match (&save_dir, &prefix) {
        (Some(dir), _) => Place::SaveDir(dir),
        (None, Some(prefix)) => Place::Prefix(prefix),
        (None, None) => Place::None,
    };
    let mut seen = BTreeSet::new();
    let sources = files
        .into_iter()
        .filter(|path| seen.insert(real_path(path)))
        .map(|path| Source {
            portable: portable_of(&path, place, &anchors),
            path,
        })
        .collect();
    (sources, prefix)
}

fn found(scanner: &dyn Scanner, game: &str, files: Vec<PathBuf>) -> Found {
    let (all, prefix) = sources_of(scanner, game, files);
    let anchors = scanner.anchors();
    let written = |source: &Source| {
        prefix
            .as_deref()
            .and_then(|p| write::target_in_prefix(&source.portable, p, &anchors.home))
            .or_else(|| portable::from_portable(&source.portable, &anchors))
            .is_some_and(|target| real_path(&target) == real_path(&source.path))
    };
    let mut unclear = missing_prefix(scanner, game);
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    let mut sources: Vec<Source> = vec![];
    for source in all {
        match places.get(&source.portable) {
            None => {
                places.insert(source.portable.clone(), sources.len());
                sources.push(source);
            }
            // Two real profiles, or two Steam libraries, with the same save path: the one a load
            // would write to.
            Some(&at) if written(&source) => sources[at] = source,
            Some(&at) if written(&sources[at]) || same_content(&sources[at].path, &source.path) => {}
            Some(&at) => {
                let both = [&sources[at], &source].map(|s| s.path.display().to_string());
                unclear.get_or_insert(GameProblem::SeveralPlaces {
                    candidates: both.to_vec(),
                });
            }
        }
    }
    Found {
        sources,
        prefix,
        unclear,
    }
}
