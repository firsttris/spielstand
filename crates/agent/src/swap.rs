//! Changing a game's files from one version to another, as a list of changes that is planned
//! first: carried out, judged after a crash, and undone.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io,
    path::{Component, Path, PathBuf},
};

use chrono::Utc;
use spielstand_core::{
    pack::{self, Source},
    stamp::Stamp,
};
use spielstand_protocol::{FileEntry, VersionMeta};

use crate::{
    config::Dirs,
    disk::{STAGING, real_path},
    flush,
    gate::Refusal,
    journal::{Change, Load, Place},
};

/// The longest file name Linux allows, in bytes.
const LONGEST_NAME: usize = 255;

/// Where the new file for `target` waits: next to it, so that it takes its place at once.
pub(crate) fn staged_name(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let staged = format!(".{name}{STAGING}");
    target.with_file_name(match staged.len() > LONGEST_NAME {
        true => format!(".{}{STAGING}", &pack::sha256_hex(name.as_bytes())[..32]),
        false => staged,
    })
}

/// `place` below `trash`, in the same folders as on the disk.
fn in_trash(trash: &Path, place: &Path) -> PathBuf {
    let folders = place.components().filter(|c| matches!(c, Component::Normal(_)));
    trash.join(folders.collect::<PathBuf>())
}

/// A new folder in the trash for one load; two in the same second have two.
pub(crate) fn trash_for(dirs: &Dirs, game: &str) -> PathBuf {
    let slug: String = spielstand_core::slug(game).chars().take(60).collect();
    let name = format!("{}-{slug}", Utc::now().format("%Y%m%dT%H%M%S"));
    std::iter::once(dirs.trash().join(&name))
        .chain((2..).map(|n| dirs.trash().join(format!("{name}~{n}"))))
        .find(|p| p.symlink_metadata().is_err())
        .expect("the numbers do not end")
}

/// The SHA-256 of the file at `place`; `None`: no file.
fn content(place: &Path) -> std::io::Result<Option<String>> {
    match place.is_file() {
        true => pack::sha256_file(place).map(Some),
        false => Ok(None),
    }
}

/// How a file looked when its change was planned.
pub(crate) struct Seen(Option<Stamp>);

impl Seen {
    fn source(place: &Path) -> [Source; 1] {
        [Source {
            portable: String::new(),
            path: place.to_path_buf(),
        }]
    }

    fn now(place: &Path) -> anyhow::Result<Self> {
        Ok(Self(match place.is_file() {
            true => pack::fingerprints(&Self::source(place))?.pop(),
            false => None,
        }))
    }

    /// Refuses when the file changed since.
    fn check(&self, place: &Path) -> anyhow::Result<()> {
        let same = match &self.0 {
            Some(stamp) => pack::check_sources(&Self::source(place), std::slice::from_ref(stamp)).is_ok(),
            None => !place.is_file(),
        };
        anyhow::ensure!(same, Refusal::Changed);
        Ok(())
    }
}

/// The changes that make the disk hold `new` at its targets and nothing at `extras`. A file that is
/// replaced goes to the trash unless `versioned` has its content, from where it could be put
/// back; extras always go there.
pub(crate) fn plan(
    new: &[(PathBuf, String)],
    extras: Vec<PathBuf>,
    versioned: &BTreeSet<String>,
    trash: &Path,
) -> anyhow::Result<Vec<(Change, Seen)>> {
    let gone = extras.into_iter().map(|place| (place, None));
    let written = new.iter().map(|(place, sha)| (place.clone(), Some(sha.clone())));
    gone.chain(written)
        .map(|(place, after)| {
            let seen = Seen::now(&place)?;
            let before = content(&place)?;
            seen.check(&place)?;
            let keep = before
                .as_ref()
                .is_some_and(|sha| after.is_none() || (before != after && !versioned.contains(sha)));
            let change = Change {
                kept: keep.then(|| Place(in_trash(trash, &place))),
                place: Place(place),
                before,
                after,
            };
            Ok((change, seen))
        })
        .collect()
}

/// Also to another file system, and what a link leads to rather than the link. Complete and under
/// its new name for good before `from` is gone.
fn move_file(from: &Path, to: &Path) -> anyhow::Result<()> {
    let dir = to.parent().unwrap_or(Path::new("/"));
    let holders = flush::create_folders(dir)?;
    if !from.is_symlink() && std::fs::rename(from, to).is_ok() {
        return Ok(holders.iter().try_for_each(|h| flush::folder(h))?);
    }
    let staged = staged_name(to);
    let modified = std::fs::metadata(from)?.modified().ok();
    flush::write(&mut File::open(from)?, modified, &staged)?;
    std::fs::rename(&staged, to)?;
    flush::folder(dir)?;
    holders.iter().try_for_each(|h| flush::folder(h))?;
    std::fs::remove_file(from)?;
    Ok(())
}

fn sync_folders<'a>(places: impl Iterator<Item = &'a Place>) -> anyhow::Result<()> {
    let folders: BTreeSet<&Path> = places.filter_map(|p| p.0.parent()).collect();
    for folder in folders.into_iter().filter(|f| f.is_dir()) {
        flush::folder(folder)?;
    }
    Ok(())
}

/// Carries the changes out, the new files being staged; what changed since they were planned is
/// not touched, nor is a file that already has its new content.
pub(crate) fn apply(changes: &[(Change, Seen)]) -> anyhow::Result<()> {
    for (change, seen) in changes {
        seen.check(&change.place.0)?;
        if let Some(kept) = &change.kept {
            move_file(&change.place.0, &kept.0)?;
        }
        if change.after.is_some() && change.after != change.before {
            std::fs::rename(staged_name(&change.place.0), &change.place.0)?;
        }
    }
    let kept = changes.iter().filter_map(|(c, _)| c.kept.as_ref());
    sync_folders(changes.iter().map(|(c, _)| &c.place).chain(kept))
}

/// What a load that did not end left behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    /// Nothing changed yet.
    Untouched,
    /// Every file is as the version has it.
    Whole,
    /// Some files are as before, some as after, and nothing else happened.
    Part,
    /// A save is neither: it was played (or something else wrote) since.
    PlayedOn,
    /// A folder is not there now, such as on a card that is not inserted.
    Away,
}

/// Judges by content only, so it is never taken for part of the load what is not. `files` are the
/// game's save files now.
pub(crate) fn judge(load: &Load, files: &[PathBuf]) -> anyhow::Result<Standing> {
    let mut all = (true, true, true);
    for c in &load.changes {
        if !is_there(c) {
            return Ok(Standing::Away);
        }
        let now = content(&c.place.0)?;
        let in_trash = c.kept.as_ref().map(|k| content(&k.0)).transpose()?.flatten();
        // Gone from its place because it is in the trash; otherwise someone deleted it.
        let taken = now.is_none() && c.before.is_some() && in_trash == c.before;
        let before = now == c.before;
        let after = now == c.after && (c.after.is_some() || c.before.is_none() || taken);
        all = (
            all.0 && before,
            all.1 && after,
            all.2 && (before || after || taken),
        );
    }
    let known: BTreeSet<PathBuf> = load
        .changes
        .iter()
        .map(|c| &c.place)
        .chain(&load.left)
        .map(|p| real_path(&p.0))
        .collect();
    let nothing_new = || files.iter().all(|f| known.contains(&real_path(f)));
    Ok(match all {
        (true, _, _) => Standing::Untouched,
        // Played on from here: that is the version's next state, new files too.
        (_, true, _) => Standing::Whole,
        (_, _, true) if nothing_new() => Standing::Part,
        _ => Standing::PlayedOn,
    })
}

fn is_there(change: &Change) -> bool {
    change.place.0.parent().is_some_and(Path::is_dir)
}

/// For a load that is [`Standing::Away`]: the folder that is not there, if what is there is changed
/// already. That is half of the load and no state of its own.
pub(crate) fn half_away(load: &Load, files: &[PathBuf]) -> anyhow::Result<Option<PathBuf>> {
    let (there, away): (Vec<Change>, Vec<Change>) = load.changes.iter().cloned().partition(is_there);
    let folder = away.first().and_then(|c| c.place.0.parent());
    let rest = Load {
        changes: there,
        ..load.clone()
    };
    let is_changed = matches!(judge(&rest, files)?, Standing::Whole | Standing::Part);
    Ok(folder.filter(|_| is_changed).map(Path::to_path_buf))
}

pub(crate) fn remove_staged(load: &Load) {
    for target in &load.targets {
        let _ = std::fs::remove_file(staged_name(&target.0));
    }
}

/// How a change is undone.
enum Undo<'a> {
    /// The file is as before, or neither state: the load never came to it, or it was written since.
    Leave,
    /// There was no file.
    ToTrash,
    FromTrash(&'a Path),
    /// From the previous version's package, by its content.
    FromPackage(&'a str),
}

fn undo_of(change: &Change) -> anyhow::Result<Undo<'_>> {
    let now = content(&change.place.0)?;
    if now == change.before || (now.is_some() && now != change.after) {
        return Ok(Undo::Leave);
    }
    let Some(before) = &change.before else {
        return Ok(Undo::ToTrash);
    };
    Ok(match &change.kept {
        Some(kept) if content(&kept.0)?.as_ref() == Some(before) => Undo::FromTrash(&kept.0),
        _ => Undo::FromPackage(before),
    })
}

fn undo(change: &Change, trash: &Path) -> anyhow::Result<()> {
    let place = &change.place.0;
    match undo_of(change)? {
        Undo::Leave => Ok(()),
        Undo::ToTrash => move_file(place, &in_trash(trash, place)),
        Undo::FromTrash(kept) => move_file(kept, place),
        Undo::FromPackage(_) => Ok(std::fs::rename(staged_name(place), place)?),
    }
}

/// Stages what comes back from the previous version's package, reading that once. A place that cannot
/// be written now is passed over, so the others still get theirs.
fn stage_previous(load: &Load, package: &dyn Fn(&VersionMeta) -> PathBuf) -> anyhow::Result<()> {
    let mut places: BTreeMap<&str, Vec<PathBuf>> = BTreeMap::new();
    for change in &load.changes {
        if let Ok(Undo::FromPackage(sha)) = undo_of(change) {
            places.entry(sha).or_default().push(staged_name(&change.place.0));
        }
    }
    if places.is_empty() {
        return Ok(());
    }
    let meta = load
        .previous
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("there is no version to take it from"))?;
    let by_content: BTreeMap<&str, &FileEntry> = meta.files.iter().map(|f| (f.sha256.as_str(), f)).collect();
    let wanted: Vec<FileEntry> = places
        .keys()
        .filter_map(|sha| by_content.get(sha).copied().cloned())
        .collect();
    let mut last: &[PathBuf] = &[];
    let read = pack::read_files(&package(meta), &meta.files, &wanted, |file, modified, input| {
        last = places.get(file.sha256.as_str()).map_or(&[], Vec::as_slice);
        let Some((first, others)) = last.split_first() else {
            return Ok(());
        };
        let written = flush::write(input, modified, first).and_then(|()| {
            let copy = |to: &PathBuf| flush::write(&mut File::open(first)?, modified, to);
            others.iter().try_for_each(copy)
        });
        if let Err(e) = written {
            tracing::warn!("{}: {e}", first.display());
            // The rest of the file, so that the next one is found; and never half of one.
            io::copy(input, &mut io::sink())?;
            last.iter().for_each(|staged| drop(std::fs::remove_file(staged)));
        }
        Ok(())
    });
    if read.is_err() {
        // Checked only after it was written.
        last.iter().for_each(|staged| drop(std::fs::remove_file(staged)));
    }
    Ok(read?)
}

/// Puts everything a load changed back as it was: from the trash, or from the previous version's
/// package. Files that were not there before go to the trash. Can be interrupted and repeated.
pub(crate) fn roll_back(load: &Load, package: &dyn Fn(&VersionMeta) -> PathBuf) -> anyhow::Result<()> {
    remove_staged(load);
    let staged = stage_previous(load, package);
    let failed = load.changes.iter().rev().filter_map(|c| {
        let e = undo(c, &load.trash.0).err()?;
        Some(format!("{}: {e:#}", c.place.0.display()))
    });
    let failed: Vec<String> = staged
        .err()
        .map(|e| format!("{e:#}"))
        .into_iter()
        .chain(failed)
        .collect();
    remove_staged(load);
    anyhow::ensure!(failed.is_empty(), "{}", failed.join("; "));
    sync_folders(load.changes.iter().map(|c| &c.place))
}

#[cfg(test)]
mod tests;
