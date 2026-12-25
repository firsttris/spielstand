//! Reading the disk into versions; `write` puts them back.
//!
//! Saves inside a Wine prefix are stored relative to the prefix (`<prefix>/drive_c/…`) and by
//! their real path: Proton and Laufzeit link `drive_c/users/<name>` to `steamuser`, so the same
//! file can be found twice; it counts once, under `steamuser`. A file that is in the version the disk
//! holds keeps the name it has there (see `file_names`). Two real profiles with the same save
//! are two files for one place: the one a version is written to is the game's, so what is backed
//! up is what a load replaces.

use std::{
    collections::{HashMap, hash_map::Entry},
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
    targets::targets,
    write::write,
};

use crate::{
    anchored, emulators,
    engine::Scanner,
    file_names::{FileNames, Known},
    hashes::Hashes,
    prefixes, spelled_twice, targets,
    unclear::Unclear,
};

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
    if let Ok(real) = dunce::canonicalize(path) {
        return real;
    }
    match (path.parent(), path.file_name()) {
        (Some(dir), Some(name)) => real_path(dir).join(name),
        _ => path.to_path_buf(),
    }
}

/// Where a save file's place is: a Switch title's save folder, or the Wine prefix most save
/// files lie in.
#[derive(Clone, Copy)]
enum Place<'a> {
    SaveDir(&'a Path),
    Prefix(&'a Path),
    None,
}

/// The place of the saves of `game`, whose main prefix is `prefix`.
fn place_of<'a>(scanner: &dyn Scanner, game: &str, prefix: Option<&'a Path>) -> Place<'a> {
    let is_save_dir = scanner.emulator_place(game).is_some_and(|place| place.is_ok());
    match prefix {
        Some(dir) if is_save_dir => Place::SaveDir(dir),
        Some(prefix) => Place::Prefix(prefix),
        None => Place::None,
    }
}

fn portable_of(path: &Path, place: Place<'_>, anchors: &Anchors, links: Links) -> String {
    let found = match place {
        Place::SaveDir(dir) => portable::to_portable_in_save_dir(path, dir),
        Place::Prefix(prefix) => {
            let real = portable::to_portable_in_prefix(&real_path(path), &real_path(prefix));
            // Plain Wine links the profile's folders to the home's (`Documents` to `~/Documents`):
            // on a PC where the prefix has its own, only the way through the prefix leads there.
            let linked = || {
                (links == Links::Inside && in_prefix(path, prefix))
                    .then(|| prefixes::prefix_of(path))
                    .flatten()
            };
            real.or_else(|| portable::to_portable_in_prefix(path, &linked()?))
        }
        Place::None => None,
    };
    found.unwrap_or_else(|| match links {
        Links::Inside => anchored::portable_path(path, anchors),
        // Their lookup gave them real paths only.
        Links::Outside => anchored::portable_path(&real_path(path), anchors),
    })
}

/// What a file is called that a link in the prefix leads to.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Links {
    /// By the way through the prefix.
    Inside,
    /// By where it is, as agents up to 0.3.23 did.
    Outside,
}

/// The names the files of `disk` would get here if no version had them, with these `anchors`.
pub(crate) fn derived_names(
    scanner: &dyn Scanner,
    game: &str,
    disk: &DiskState,
    anchors: &Anchors,
    links: Links,
) -> Vec<String> {
    let place = place_of(scanner, game, disk.prefix.as_deref());
    let name = |source: &Source| portable_of(&source.path, place, anchors, links);
    disk.sources.iter().map(name).collect()
}

/// The save files of `game`, called as in `names` where they are there already.
pub fn read(scanner: &dyn Scanner, game: &str, names: &FileNames) -> anyhow::Result<DiskState> {
    let Found { sources, prefix, .. } = fresh(scanner, game, names)?;
    state(sources, prefix, pack::describe)
}

/// [`read`], without reading again what has not changed since: for comparing the disk with a known
/// version. Not for what gets packed or was just written. `files` are the game's save files as
/// the scanner found them for deciding (`Scanner::save_files_for_deciding`).
pub fn read_changed(
    scanner: &dyn Scanner,
    game: &str,
    files: Vec<PathBuf>,
    names: &FileNames,
    hashes: &Hashes,
) -> anyhow::Result<DiskState> {
    let Found { sources, prefix, .. } =
        found(scanner, game, only_saves(scanner, game, files), names).clear()?;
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
pub fn find(scanner: &dyn Scanner, game: &str, names: &FileNames) -> Found {
    found(
        scanner,
        game,
        only_saves(scanner, game, scanner.save_places(game)),
        names,
    )
}

/// Fresh discovery for captures; reporting's cached save places are insufficient here.
pub(crate) fn fresh(scanner: &dyn Scanner, game: &str, names: &FileNames) -> anyhow::Result<Found> {
    Ok(found(scanner, game, save_files(scanner, game)?, names).clear()?)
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

pub(crate) fn same_content(a: &Path, b: &Path) -> bool {
    let [a, b] = [a, b].map(pack::sha256_file);
    a.is_ok_and(|a| b.is_ok_and(|b| a == b))
}

/// Every real file among `files` once. Of the ways that lead to it, through the game's own prefix
/// comes first, then one outside the prefixes: any prefix can link to the home.
fn once(scanner: &dyn Scanner, game: &str, files: Vec<PathBuf>, prefix: Option<&Path>) -> Vec<PathBuf> {
    let own = scanner.own_prefix(game);
    let rank = |file: &Path| match prefixes::prefix_of(file) {
        Some(_) if own.as_deref().is_some_and(|own| in_prefix(file, own)) => 0,
        None => 1,
        Some(_) if prefix.is_some_and(|prefix| in_prefix(file, prefix)) => 2,
        Some(_) => 3,
    };
    let mut at: HashMap<PathBuf, usize> = HashMap::new();
    let mut out: Vec<PathBuf> = vec![];
    for file in files {
        match at.entry(real_path(&file)) {
            Entry::Vacant(new) => {
                new.insert(out.len());
                out.push(file);
            }
            Entry::Occupied(known) => {
                let known = &mut out[*known.get()];
                if rank(&file) < rank(known) {
                    *known = file;
                }
            }
        }
    }
    // Through another prefix than the saves are in, a link says nothing about the game.
    let as_it_is = |file: PathBuf| {
        let real = (rank(&file) == 3).then(|| real_path(&file));
        real.filter(|real| prefixes::prefix_of(real).is_none())
            .unwrap_or(file)
    };
    out.into_iter().map(as_it_is).collect()
}

/// Every real file among `files` once, with its portable path, and the prefix they are in.
pub(crate) fn sources_of(
    scanner: &dyn Scanner,
    game: &str,
    files: Vec<PathBuf>,
    names: &FileNames,
) -> (Vec<Source>, Option<PathBuf>) {
    let (sources, prefix, _) = named(scanner, game, files, names);
    (sources, prefix)
}

fn named<'a>(
    scanner: &dyn Scanner,
    game: &str,
    files: Vec<PathBuf>,
    names: &'a FileNames,
) -> (Vec<Source>, Option<PathBuf>, Known<'a>) {
    let anchors = scanner.anchors();
    let save_dir = scanner.emulator_place(game).and_then(Result::ok).map(|p| p.dir);
    let prefix = save_dir.or_else(|| prefixes::main_of(&files));
    let place = place_of(scanner, game, prefix.as_deref());
    let known = Known::on_disk(names, game, &anchors, prefix.as_deref());
    let sources = once(scanner, game, files, prefix.as_deref())
        .into_iter()
        .map(|path| Source {
            portable: known.name(&path, portable_of(&path, place, &anchors, Links::Inside)),
            path,
        })
        .collect();
    (sources, prefix, known)
}

/// Two names that are one file for a game in a Wine prefix, its own or one in a launcher's folder.
fn is_same_ignoring_case(a: &str, b: &str) -> bool {
    portable::split_at_drive_c(a).is_some() && a.to_lowercase() == b.to_lowercase()
}

/// Two files for one place: which one counts, if that is clear.
enum Rival {
    First,
    Second,
    Unclear,
}

fn found(scanner: &dyn Scanner, game: &str, files: Vec<PathBuf>, names: &FileNames) -> Found {
    let (all, prefix, known) = named(scanner, game, files, names);
    let anchors = scanner.anchors();
    let written = |source: &Source| {
        let name = std::slice::from_ref(&source.portable);
        let target = targets::places_of(name, game, &anchors, prefix.as_deref()).pop();
        target.is_some_and(|(_, target)| real_path(&target) == real_path(&source.path))
    };
    let rival = |first: &Source, second: &Source| {
        // Two real profiles, or two Steam libraries, with the same save path: the one a load
        // would write to.
        let same_name = first.portable == second.portable;
        if same_name && written(second) {
            return Rival::Second;
        }
        if same_name && written(first) {
            return Rival::First;
        }
        // Also a file that is there in two spellings, of which the game uses one: which one is the
        // save is for the person to say, unless it makes no difference.
        match same_content(&first.path, &second.path) {
            true if known.has(&second.portable) => Rival::Second,
            true => Rival::First,
            false => Rival::Unclear,
        }
    };
    let (all, twice) = spelled_twice::one_folder(all, prefix.as_deref(), &known);
    let mut unclear = missing_prefix(scanner, game).or(twice);
    let mut places: HashMap<String, Vec<usize>> = HashMap::new();
    let mut sources: Vec<Source> = vec![];
    for source in all {
        let at = places.entry(source.portable.to_lowercase()).or_default();
        // A version can have both spellings, each a file of its own.
        let clashes = |other: &Source| {
            let both_known = || known.has(&other.portable) && known.has(&source.portable);
            other.portable == source.portable
                || (is_same_ignoring_case(&other.portable, &source.portable) && !both_known())
        };
        let Some(first) = at.iter().copied().find(|at| clashes(&sources[*at])) else {
            at.push(sources.len());
            sources.push(source);
            continue;
        };
        match rival(&sources[first], &source) {
            Rival::First => {}
            Rival::Second => sources[first] = source,
            Rival::Unclear => {
                let both = [&sources[first], &source].map(|s| s.path.display().to_string());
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
