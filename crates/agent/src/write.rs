//! Writing versions to the disk.
//!
//! The rule: before anything is written, the state on the disk exists as a version. A version is
//! staged next to each target and checked, then, in the game's turn to be written (see `gate`),
//! swapped in, if the disk still holds what was backed up. Files the version does not have go to
//! the agent's trash, never away; so does a file in a target's place that is in no version. If
//! any step fails, the state from before is put back.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use chrono::Utc;
use spielstand_core::{
    custom,
    pack::{self, Source},
    portable::{self, Anchors},
};
use spielstand_protocol::VersionMeta;

use crate::{
    anchored,
    config::Dirs,
    disk::{self, STAGING, in_prefix, real_path},
    engine::Scanner,
    gate::Refusal,
    locks::Held,
    prefixes,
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
    meta.files
        .iter()
        .map(|f| {
            let target = if portable::is_in_save_dir(&f.path) {
                let dir = prefix.ok_or_else(|| anyhow::anyhow!("no save folder for {} here", meta.game))?;
                portable::resolve_in_save_dir(&f.path, dir)
            } else if portable::is_in_prefix(&f.path) {
                let prefix =
                    prefix.ok_or_else(|| anyhow::anyhow!("no Wine prefix for {} here", meta.game))?;
                target_in_prefix(&f.path, prefix, &anchors.home)
            } else {
                portable::from_portable(&f.path, anchors)
            }
            .ok_or_else(|| anyhow::anyhow!("no place for {} on this device", f.path))?;
            anyhow::ensure!(
                anchored::is_allowed_target(&target, anchors, prefix),
                "refusing to write {}",
                target.display()
            );
            Ok((f.path.clone(), target))
        })
        .collect()
}

struct Planned {
    target: PathBuf,
    staged: PathBuf,
}

/// New files next to their targets; the ones not swapped in are gone when this is dropped.
struct Staged(Vec<Planned>);

impl Staged {
    /// The targets that hold their new file already.
    fn swapped_in(&self) -> Vec<PathBuf> {
        let swapped = |p: &&Planned| p.staged.symlink_metadata().is_err() && p.target.is_file();
        self.0.iter().filter(swapped).map(|p| p.target.clone()).collect()
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(&p.staged);
        }
    }
}

fn staged_name(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    target.with_file_name(format!(".{name}{STAGING}"))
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

fn stage(disk: Disk<'_>, package: Package<'_>, places: &[(String, PathBuf)]) -> anyhow::Result<Staged> {
    let files = &package.meta.files;
    let contents = pack::unpack(package.blob, files)?;
    let mut staged = Staged(Vec::with_capacity(places.len()));
    refuse_protected(places, &disk.scanner.anchors().home)?;
    for (portable, target) in places {
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let new = staged_name(target);
        // Known before it is written: a full disk leaves a part of it.
        staged.0.push(Planned {
            target: target.clone(),
            staged: new.clone(),
        });
        std::fs::write(&new, &contents[portable])?;
        std::fs::File::open(&new)?.sync_all()?;
        anyhow::ensure!(
            files
                .iter()
                .any(|f| &f.path == portable && pack::sha256_file(&new).is_ok_and(|sha| sha == f.sha256)),
            "staged {} does not match",
            target.display()
        );
    }
    Ok(staged)
}

/// Files of one write that are kept in the trash.
struct Trash {
    dir: PathBuf,
    /// The contents that are in a version: replacing them loses nothing.
    versioned: BTreeSet<String>,
    /// What is in no version, with where it was: put back if the write fails.
    only_here: Vec<(PathBuf, PathBuf)>,
}

impl Trash {
    fn new(dirs: &Dirs, game: &str, versions: impl Iterator<Item = VersionMeta>) -> Self {
        Self {
            dir: dirs.trash().join(format!(
                "{}-{}",
                Utc::now().format("%Y%m%dT%H%M%S"),
                spielstand_core::slug(game)
            )),
            versioned: versions.flat_map(|m| m.files).map(|f| f.sha256).collect(),
            only_here: vec![],
        }
    }

    /// Whether the content of `file` is in a version; a file that changes while it is read is not.
    fn is_versioned(&self, file: &Path) -> bool {
        let source = [Source {
            portable: String::new(),
            path: file.to_path_buf(),
        }];
        pack::fingerprints(&source).is_ok_and(|before| {
            pack::sha256_file(file).is_ok_and(|sha| self.versioned.contains(&sha))
                && pack::check_sources(&source, &before).is_ok()
        })
    }

    fn take(&mut self, file: &Path) -> anyhow::Result<()> {
        let versioned = self.is_versioned(file);
        std::fs::create_dir_all(&self.dir)?;
        let name = trash_name(file);
        // Never over what is there: a second write in the same second, or `a/b` and `a_b`.
        let kept = std::iter::once(self.dir.join(&name))
            .chain((2..).map(|n| self.dir.join(format!("{name}~{n}"))))
            .find(|p| p.symlink_metadata().is_err())
            .expect("the numbers do not end");
        move_file(file, &kept)?;
        if !versioned {
            self.only_here.push((kept, file.to_path_buf()));
        }
        Ok(())
    }

    /// Puts the files that are in no version back where they were.
    fn give_back(&mut self) -> anyhow::Result<()> {
        let failed: Vec<String> = std::mem::take(&mut self.only_here)
            .into_iter()
            .filter_map(|(kept, place)| {
                let e = move_file(&kept, &place).err()?;
                Some(format!("{} stays in {}: {e:#}", place.display(), kept.display()))
            })
            .collect();
        anyhow::ensure!(failed.is_empty(), "{}", failed.join("; "));
        Ok(())
    }
}

/// The longest name in the trash; file systems take 255 bytes, and a number may follow.
const TRASH_NAME: usize = 200;

/// The whole path as one name; of a longer one the end, after a hash of all of it.
fn trash_name(file: &Path) -> String {
    let name = file.to_string_lossy().replace(['/', '\\'], "_");
    if name.len() <= TRASH_NAME {
        return name;
    }
    let hash = &pack::sha256_hex(name.as_bytes())[..16];
    let start = (name.len() + hash.len() + 1 - TRASH_NAME..)
        .find(|at| name.is_char_boundary(*at))
        .expect("the end is a boundary");
    format!("{hash}_{}", &name[start..])
}

/// Also to another file system.
fn move_file(from: &Path, to: &Path) -> anyhow::Result<()> {
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to)?;
        std::fs::remove_file(from)?;
    }
    Ok(())
}

/// The game's save files that are not part of the version now going to `places`.
fn extras(disk: Disk<'_>, game: &str, places: &[(String, PathBuf)]) -> Vec<PathBuf> {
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
    // The same save in another real profile of the prefix does not count either (`disk::found`).
    let other_profile = |s: &Source| {
        portables.contains(s.portable.as_str()) && disk.prefix.is_some_and(|p| in_prefix(&s.path, p))
    };
    let (sources, _) = disk::sources_of(disk.scanner, game, disk::save_files(disk.scanner, game));
    sources
        .into_iter()
        .filter(|s| !elsewhere(&s.path) && !other_profile(s))
        .map(|s| real_path(&s.path))
        .filter(|real| !targets.contains(real))
        .collect()
}

fn swap_in(
    disk: Disk<'_>,
    meta: &VersionMeta,
    places: &[(String, PathBuf)],
    staged: &Staged,
    trash: &mut Trash,
) -> anyhow::Result<()> {
    for extra in extras(disk, &meta.game, places) {
        trash.take(&extra)?;
    }
    for p in &staged.0 {
        if p.target.is_file() && !trash.is_versioned(&p.target) {
            trash.take(&p.target)?;
        }
        std::fs::rename(&p.staged, &p.target)?;
    }
    let check = disk::read(disk.scanner, &meta.game)?;
    anyhow::ensure!(
        check.content_hash.as_deref() == Some(meta.content_hash.as_str()),
        "after writing, the disk does not hold {}",
        meta.id
    );
    Ok(())
}

fn put(disk: Disk<'_>, package: Package<'_>, trash: &mut Trash) -> anyhow::Result<()> {
    let places = targets(package.meta, &disk.scanner.anchors(), disk.prefix)?;
    let staged = stage(disk, package, &places)?;
    swap_in(disk, package.meta, &places, &staged, trash)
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
    let mut trash = Trash::new(dirs, &meta.game, std::iter::once(meta.clone()));
    let there = disk::read(scanner, &meta.game)?.files;
    trash.versioned.extend(there.into_iter().map(|f| f.sha256));
    put(disk, Package { meta, blob }, &mut trash)
}

/// Writes `new` once `turn` allows it, if the disk still holds `before`; if the write fails, puts
/// that back.
pub fn write_or_roll_back(
    disk: Disk<'_>,
    new: Package<'_>,
    before: &Before<'_>,
    turn: impl FnOnce() -> anyhow::Result<Held>,
) -> anyhow::Result<()> {
    let game = &new.meta.game;
    let places = targets(new.meta, &disk.scanner.anchors(), disk.prefix)?;
    let staged = stage(disk, new, &places)?;
    let _turn = turn()?;
    let now = disk::read(disk.scanner, game)?.content_hash;
    if now.is_some() && now.as_deref() != before.content_hash {
        return Err(Refusal::Changed.into());
    }
    let versions = std::iter::once(new.meta).chain(before.version);
    let mut trash = Trash::new(disk.dirs, game, versions.cloned());
    let Err(e) = swap_in(disk, new.meta, &places, &staged, &mut trash) else {
        return Ok(());
    };
    let swapped = staged.swapped_in();
    // Not over the staged files of the version put back
    drop(staged);
    let back = match before.version {
        Some(meta) => {
            let blob = (before.package)(meta);
            put(disk, Package { meta, blob: &blob }, &mut trash)
        }
        // There were no saves: a part of the new version would look like this PC's own state.
        None => swapped.iter().try_for_each(|file| trash.take(file)),
    };
    match back.and(trash.give_back()) {
        Ok(()) => Err(e),
        Err(back) => anyhow::bail!("{e:#}; putting the previous state back also failed: {back:#}"),
    }
}

#[cfg(test)]
mod tests;
