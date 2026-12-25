//! Writing versions to the disk.
//!
//! The rule: before anything is written, the state on the disk exists as a version. A version is
//! staged next to each target and checked, then, in the game's turn to be written (see `gate`),
//! swapped in, if the disk still holds what was backed up. Files the version does not have go to
//! the agent's trash, never away; so does a file in a target's place that is in no version. If
//! any step fails, the state from before is put back; if the process ends in between, `settle` does
//! that later, by the record in `journal`.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
};

use spielstand_core::{
    custom,
    pack::{self, Source},
    portable::{self, documents},
};
use spielstand_protocol::{FileEntry, GameProblem, VersionMeta};

use crate::{
    config::Dirs,
    disk::{self, in_prefix, real_path},
    engine::Scanner,
    file_names::FileNames,
    flush,
    gate::Refusal,
    home_documents,
    journal::{self, Change, Load, Place},
    locks::Held,
    origin::Origins,
    prefixes,
    swap::{self, Seen, staged_name},
    targets::targets,
    unclear::Unclear,
};

/// The disk a version is written to; `prefix` is the game's prefix here.
#[derive(Clone, Copy)]
pub struct Disk<'a> {
    pub dirs: &'a Dirs,
    pub scanner: &'a dyn Scanner,
    pub prefix: Option<&'a Path>,
}

/// A version and its package.
#[derive(Clone, Copy)]
pub struct Package<'a> {
    pub meta: &'a VersionMeta,
    pub blob: &'a Path,
}

/// What the write replaces.
pub struct Before<'a> {
    /// The content hash of the state on the disk that is a version; `None`: there are no saves.
    pub content_hash: Option<&'a str>,
    /// That version, to put it back.
    pub version: Option<&'a VersionMeta>,
    /// Where its package is, asked only then: a flow that sends the outbox moves it.
    pub package: &'a dyn Fn(&VersionMeta) -> PathBuf,
}

/// New files next to their targets; the ones not swapped in are gone when this is dropped.
struct Staged<'a>(&'a Load);

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        swap::remove_staged(self.0);
    }
}

/// Whoever made the version, nothing is written where keys and passwords are, or where it would run.
fn refuse_protected(places: &[(String, PathBuf)], home: &Path) -> anyhow::Result<()> {
    let protected = places.iter().find(|(_, t)| {
        custom::is_protected_file(t, home) || custom::is_protected_file(&real_path(t), &real_path(home))
    });
    match protected {
        Some((_, target)) => anyhow::bail!(
            "{} lies where keys, passwords or programs that start by themselves are; nothing was written",
            target.display()
        ),
        None => Ok(()),
    }
}

/// Each file goes from the package straight to its place's neighbour, without holding one in memory;
/// every one is checked against its hash on the way, and the package against the list.
fn stage(package: Package<'_>, places: &[(String, PathBuf)]) -> anyhow::Result<()> {
    let targets: BTreeMap<&str, &Path> = places.iter().map(|(p, t)| (p.as_str(), t.as_path())).collect();
    let files = &package.meta.files;
    pack::read_files(package.blob, files, files, |file, modified, input| {
        let Some(target) = targets.get(file.path.as_str()) else {
            return Ok(());
        };
        if let Some(dir) = target.parent() {
            flush::create_folders(dir)?
                .iter()
                .try_for_each(|d| flush::folder(d))?;
        }
        flush::write(input, modified, &staged_name(target))
    })?;
    for file in files {
        let staged = targets.get(file.path.as_str()).map(|t| staged_name(t));
        let holds = staged.is_some_and(|s| pack::sha256_file(&s).is_ok_and(|sha| sha == file.sha256));
        anyhow::ensure!(holds, "staged {} does not match", file.path);
    }
    Ok(())
}

/// What the version says it holds is what it was backed up as: a list that was changed since would
/// be written, and only then found wrong.
fn refuse_changed(meta: &VersionMeta) -> anyhow::Result<()> {
    anyhow::ensure!(
        pack::content_hash(&meta.files) == meta.content_hash,
        "the file list of version {} does not match its hash; nothing was written",
        meta.id
    );
    Ok(())
}

/// The game's save files that are not part of the version now going to `places`.
fn extras(disk: Disk<'_>, version: &VersionMeta, places: &[(String, PathBuf)]) -> io::Result<Vec<PathBuf>> {
    let game = &version.game;
    // Compared by real path: a file seen through a linked profile folder is the same file.
    let targets: BTreeSet<PathBuf> = places.iter().map(|(_, t)| real_path(t)).collect();
    let portables: BTreeSet<&str> = places.iter().map(|(p, _)| p.as_str()).collect();
    // Writing into the game's own prefix leaves saves in other prefixes alone: once the own
    // prefix holds the new state, they no longer count as the game's (see `disk::save_files`).
    let own = disk.prefix.filter(|p| {
        disk.scanner
            .own_prefix(game)
            .is_some_and(|own| real_path(&own) == real_path(p))
    });
    let elsewhere = |f: &Path| own.is_some_and(|own| prefixes::is_in_another_prefix(f, own));
    // The same save in another real profile of the prefix, or in another Steam library, does not
    // count either (`disk::found`).
    let anchors = disk.scanner.anchors();
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    let spelled: BTreeSet<String> = targets.iter().map(|target| lower(target)).collect();
    // But the copy in a folder that differs in case only does: left there, it would differ from the new
    // state, and nobody could say which of the two the game reads (`spelled_twice`).
    let is_other_spelling = |s: &Source| {
        let real = real_path(&s.path);
        !targets.contains(&real) && spelled.contains(&lower(&real))
    };
    let other_copy = |s: &Source| {
        let is_beside = !portable::windows::needs_prefix(&s.portable, &anchors)
            || disk.prefix.is_some_and(|p| in_prefix(&s.path, p));
        // In the home's documents there is one place for a name. Not the target: here the name means the
        // prefix's, and the home would keep an older state of the same save. Asked by where the file is:
        // one in another profile can have the same name, and is in no version.
        let is_older = home_documents::has_saves([s.path.as_path()], &anchors);
        portables.contains(s.portable.as_str()) && is_beside && !is_older && !is_other_spelling(s)
    };
    let (sources, _) = disk::sources_of(
        disk.scanner,
        game,
        disk::save_files(disk.scanner, game)?,
        &FileNames::of(version),
    );
    let extras = sources
        .into_iter()
        .filter(|s| !elsewhere(&s.path) && !other_copy(s))
        .map(|s| real_path(&s.path))
        .filter(|real| !targets.contains(real));
    Ok(extras.collect())
}

/// `places`, but a link to another of the game's saves is written through: that file counts once,
/// so one of the two names would keep the old state. Not when the version has both.
fn through_links(
    disk: Disk<'_>,
    game: &str,
    places: Vec<(String, PathBuf)>,
) -> io::Result<Vec<(String, PathBuf)>> {
    if !places.iter().any(|(_, t)| t.is_symlink()) {
        return Ok(places);
    }
    let saves: BTreeSet<PathBuf> = disk::save_files(disk.scanner, game)?
        .iter()
        .map(|f| real_path(f))
        .collect();
    let taken: Vec<PathBuf> = places.iter().map(|(_, t)| t.clone()).collect();
    let through = |target: PathBuf| match target.is_symlink().then(|| real_path(&target)) {
        Some(real) if saves.contains(&real) && !taken.contains(&real) => real,
        _ => target,
    };
    Ok(places.into_iter().map(|(p, t)| (p, through(t))).collect())
}

/// What `new` will change, before anything on the disk is touched.
fn begin(disk: Disk<'_>, new: Package<'_>, previous: Option<&VersionMeta>) -> anyhow::Result<Begun> {
    let game = &new.meta.game;
    refuse_changed(new.meta)?;
    let places = targets(disk.scanner, new.meta, disk.prefix)?;
    refuse_protected(&places, &disk.scanner.anchors().home)?;
    let places = through_links(disk, game, places)?;
    let load = Load {
        version: new.meta.clone(),
        previous: previous.cloned(),
        targets: places.iter().map(|(_, t)| Place(t.clone())).collect(),
        changes: vec![],
        left: vec![],
        trash: Place(swap::trash_for(disk.dirs, game)),
    };
    // Known before anything is staged: a crash or a full disk leaves files, or parts of them.
    journal::write(disk.dirs, &load)?;
    Ok(Begun { load, places })
}

struct Begun {
    load: Load,
    places: Vec<(String, PathBuf)>,
}

/// What changes on the disk, noted down before the first change.
struct Planned {
    load: Load,
    changes: Vec<(Change, Seen)>,
}

/// `versioned` are the contents of the state on the disk that are in a version: replacing them
/// loses nothing.
fn plan(disk: Disk<'_>, begun: &Begun, versioned: &BTreeSet<String>) -> anyhow::Result<Planned> {
    let Begun { load, places } = begun;
    let game = &load.version.game;
    let new: Vec<(PathBuf, String)> = places
        .iter()
        .zip(&load.version.files)
        .map(|((_, target), file)| (target.clone(), file.sha256.clone()))
        .collect();
    let changes = swap::plan(
        &new,
        extras(disk, &load.version, places)?,
        versioned,
        &load.trash.0,
    )?;
    let left = disk::every_save_file(disk.scanner, game)?;
    let load = Load {
        changes: changes.iter().map(|(c, _)| c.clone()).collect(),
        left: left.into_iter().map(Place).collect(),
        ..load.clone()
    };
    journal::write(disk.dirs, &load)?;
    Ok(Planned { load, changes })
}

/// Says where the saves are now.
fn swap_in(disk: Disk<'_>, planned: &Planned) -> anyhow::Result<Origins> {
    swap::apply(&planned.changes)?;
    let meta = &planned.load.version;
    let check = disk::read(disk.scanner, &meta.game, &FileNames::of(meta))?;
    if check.content_hash.as_deref() != Some(meta.content_hash.as_str()) {
        // The documents of the home are not where the game reads: those of a prefix nobody named.
        let is_in_documents = |f: &FileEntry| documents::folder_of(&f.path).is_some();
        let unnamed = disk.prefix.is_none() && !cfg!(windows) && meta.files.iter().any(is_in_documents);
        return match unnamed && check.files.is_empty() {
            true => Err(Unclear(GameProblem::NoPrefix).into()),
            false => Err(anyhow::anyhow!(
                "after writing, the disk does not hold {}",
                meta.id
            )),
        };
    }
    let places: BTreeMap<&str, PathBuf> = check
        .sources
        .iter()
        .map(|s| (s.portable.as_str(), real_path(&s.path)))
        .collect();
    // The lookup may call another file so, which happens to have the same content.
    let is_there = |(file, target): (&FileEntry, &Place)| {
        places
            .get(file.path.as_str())
            .is_some_and(|at| *at == real_path(&target.0))
    };
    let elsewhere = meta
        .files
        .iter()
        .zip(&planned.load.targets)
        .find(|pair| !is_there(*pair));
    if let Some((file, target)) = elsewhere {
        anyhow::bail!(
            "{} was written to {}, but the game's save is another one",
            file.path,
            target.0.display()
        );
    }
    let place = check.prefix.as_deref();
    Ok(Origins::of(disk.scanner, &meta.game, &check.sources, place))
}

/// Writes `meta` (its package at `blob`) to the disk. The caller has made a version of what is
/// there; the agent writes through [`write_or_roll_back`], which checks that.
pub fn write(
    dirs: &Dirs,
    scanner: &dyn Scanner,
    meta: &VersionMeta,
    blob: &Path,
    prefix: Option<&Path>,
) -> anyhow::Result<()> {
    let disk = Disk {
        dirs,
        scanner,
        prefix,
    };
    let there = disk::read(scanner, &meta.game, &FileNames::of(meta))?.files;
    let versioned = there.into_iter().map(|f| f.sha256).collect();
    let new = Package { meta, blob };
    let begun = begin(disk, new, None)?;
    let _staged = Staged(&begun.load);
    let written = stage(new, &begun.places)
        .and_then(|()| plan(disk, &begun, &versioned))
        .and_then(|planned| swap_in(disk, &planned));
    written.and_then(|_| journal::remove(dirs, &meta.game))
}

/// Writes `new` once `turn` allows it, if the disk still holds `before`; if the write fails, puts
/// that back. Says where the saves are then. The record of the load stays until the caller noted the
/// game's new base, or until what could not be put back is settled later.
pub fn write_or_roll_back(
    disk: Disk<'_>,
    new: Package<'_>,
    before: &Before<'_>,
    turn: impl FnOnce() -> anyhow::Result<Held>,
) -> anyhow::Result<Origins> {
    let game = &new.meta.game;
    // One whose folder is away stays to be settled, unless this load takes its place.
    let unsettled = journal::read(disk.dirs, game).ok().flatten();
    let begun = begin(disk, new, before.version)?;
    let staged = Staged(&begun.load);
    let names = before.version.map(FileNames::of).unwrap_or_default();
    let previous = before.version.iter().flat_map(|m| &m.files);
    let versioned = previous.map(|f| f.sha256.clone()).collect();
    let ready = stage(new, &begun.places).and_then(|()| {
        let turn = turn()?;
        let now = disk::read(disk.scanner, game, &names)?.content_hash;
        let same = now.is_none() || now.as_deref() == before.content_hash;
        anyhow::ensure!(same, Refusal::Changed);
        Ok((turn, plan(disk, &begun, &versioned)?))
    });
    let (_turn, planned) = match ready {
        Ok(ready) => ready,
        Err(e) => {
            match &unsettled {
                Some(load) => journal::write(disk.dirs, load)?,
                None => journal::remove(disk.dirs, game)?,
            }
            return Err(e);
        }
    };
    let e = match swap_in(disk, &planned) {
        Ok(origins) => return Ok(origins),
        Err(e) => e,
    };
    drop(staged);
    match swap::roll_back(&planned.load, before.package).and_then(|()| journal::remove(disk.dirs, game)) {
        Ok(()) => Err(e),
        Err(back) => anyhow::bail!("{e:#}; putting the previous state back also failed: {back:#}"),
    }
}

#[cfg(test)]
mod tests;
