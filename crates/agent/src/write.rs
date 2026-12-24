//! Writing versions to the disk.
//!
//! The rule: before anything is written, the state on the disk exists as a version. A version is
//! staged next to each target and checked, then, in the game's turn to be written (see `gate`),
//! swapped in, if the disk still holds what was backed up. Files the version does not have go to
//! the agent's trash, never away; so does a file in a target's place that is in no version. If
//! any step fails, the state from before is put back; if the process ends in between, `settle` does
//! that later, by the record in `journal`.

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

use spielstand_core::{
    custom,
    pack::{self, Source},
    portable::{self, Anchors, Unplaced},
};
use spielstand_protocol::{GameProblem, VersionMeta};

use crate::{
    anchored,
    config::Dirs,
    disk::{self, in_prefix, real_path},
    engine::Scanner,
    flush,
    gate::Refusal,
    journal::{self, Change, Load, Place},
    locks::Held,
    origin::Origins,
    prefixes,
    swap::{self, Seen, staged_name},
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

/// The user name plain Wine would give a new profile: the home folder's name.
fn linux_user(home: &Path) -> String {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| home.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| "steamuser".into())
}

/// Where a `<prefix>/…` path goes in `prefix`: into the profile Proton uses, or the only one.
pub(crate) fn target_in_prefix(path: &str, prefix: &Path, home: &Path) -> Option<PathBuf> {
    portable::resolve_in_prefix(path, prefix, &prefixes::wine_users(prefix), &linux_user(home))
}

/// Where each file of `meta` goes on this device; `prefix` is the game's prefix here.
pub fn targets(
    meta: &VersionMeta,
    anchors: &Anchors,
    prefix: Option<&Path>,
) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let places = places(meta, anchors, prefix)?;
    if anchors.windows.is_some() {
        refuse_same_name(&places)?;
    }
    Ok(places)
}

/// `Save` and `save` are two files on Linux and one on Windows: one would replace the other.
fn refuse_same_name(places: &[(String, PathBuf)]) -> anyhow::Result<()> {
    let mut seen = BTreeSet::new();
    let twice = places
        .iter()
        .find(|(_, target)| !seen.insert(target.to_string_lossy().to_lowercase()));
    match twice {
        Some((_, target)) => anyhow::bail!(
            "two files of the version have the same name here: {}",
            target.display()
        ),
        None => Ok(()),
    }
}

fn places(
    meta: &VersionMeta,
    anchors: &Anchors,
    prefix: Option<&Path>,
) -> anyhow::Result<Vec<(String, PathBuf)>> {
    meta.files
        .iter()
        .map(|f| {
            let unplaced = || anyhow::anyhow!("no place for {} on this device", f.path);
            let target = if portable::is_in_save_dir(&f.path) {
                let dir = prefix.ok_or_else(|| anyhow::anyhow!("no save folder for {} here", meta.game))?;
                portable::resolve_in_save_dir(&f.path, dir).ok_or_else(unplaced)?
            } else if portable::windows::needs_prefix(&f.path, anchors) {
                let prefix =
                    prefix.ok_or_else(|| anyhow::anyhow!("no Wine prefix for {} here", meta.game))?;
                target_in_prefix(&f.path, prefix, &anchors.home).ok_or_else(unplaced)?
            } else {
                portable::place(&f.path, anchors).map_err(|e| match e {
                    Unplaced::Unknown => unplaced(),
                    Unplaced::NotInstalled(place) => Unclear(GameProblem::PlaceMissing { place }).into(),
                    Unplaced::Several(places) => {
                        let candidates = places.iter().map(|p| p.display().to_string()).collect();
                        Unclear(GameProblem::SeveralPlaces { candidates }).into()
                    }
                })?
            };
            anyhow::ensure!(
                anchored::is_allowed_target(&target, anchors, prefix),
                "refusing to write {}",
                target.display()
            );
            Ok((f.path.clone(), target))
        })
        .collect()
}

/// New files next to their targets; the ones not swapped in are gone when this is dropped.
struct Staged<'a>(&'a Load);

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        swap::remove_staged(self.0);
    }
}

/// Whoever made the version, nothing is written where keys and passwords are.
fn refuse_protected(places: &[(String, PathBuf)], home: &Path) -> anyhow::Result<()> {
    let protected = places.iter().find(|(_, t)| {
        custom::is_protected_file(t, home) || custom::is_protected_file(&real_path(t), &real_path(home))
    });
    match protected {
        Some((_, target)) => anyhow::bail!(
            "{} lies in a folder for keys or passwords; nothing was written",
            target.display()
        ),
        None => Ok(()),
    }
}

fn stage(package: Package<'_>, places: &[(String, PathBuf)]) -> anyhow::Result<()> {
    let files = &package.meta.files;
    let contents = pack::unpack(package.blob, files)?;
    for (portable, target) in places {
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let new = staged_name(target);
        std::fs::write(&new, &contents[portable])?;
        flush::file(&new)?;
        anyhow::ensure!(
            files
                .iter()
                .any(|f| &f.path == portable && pack::sha256_file(&new).is_ok_and(|sha| sha == f.sha256)),
            "staged {} does not match",
            target.display()
        );
    }
    Ok(())
}

/// The game's save files that are not part of the version now going to `places`.
fn extras(disk: Disk<'_>, game: &str, places: &[(String, PathBuf)]) -> io::Result<Vec<PathBuf>> {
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
    let elsewhere = |f: &Path| own.is_some_and(|own| prefixes::prefix_of(f).is_some() && !in_prefix(f, own));
    // The same save in another real profile of the prefix, or in another Steam library, does not
    // count either (`disk::found`).
    let anchors = disk.scanner.anchors();
    let other_copy = |s: &Source| {
        let is_beside = !portable::windows::needs_prefix(&s.portable, &anchors)
            || disk.prefix.is_some_and(|p| in_prefix(&s.path, p));
        portables.contains(s.portable.as_str()) && is_beside
    };
    let (sources, _) = disk::sources_of(disk.scanner, game, disk::save_files(disk.scanner, game)?);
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
    let saves = disk::save_files(disk.scanner, game)?;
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
    let places = targets(new.meta, &disk.scanner.anchors(), disk.prefix)?;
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
    let changes = swap::plan(&new, extras(disk, game, places)?, versioned, &load.trash.0)?;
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
    let check = disk::read(disk.scanner, &meta.game)?;
    anyhow::ensure!(
        check.content_hash.as_deref() == Some(meta.content_hash.as_str()),
        "after writing, the disk does not hold {}",
        meta.id
    );
    Ok(Origins::of(&meta.game, &check.sources, check.prefix.as_deref()))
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
    let there = disk::read(scanner, &meta.game)?.files;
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
    let previous = before.version.iter().flat_map(|m| &m.files);
    let versioned = previous.map(|f| f.sha256.clone()).collect();
    let ready = stage(new, &begun.places).and_then(|()| {
        let turn = turn()?;
        let now = disk::read(disk.scanner, game)?.content_hash;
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
