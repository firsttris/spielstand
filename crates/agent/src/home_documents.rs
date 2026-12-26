//! Whether a version's names in the home's documents (`<home>/Dokumente/…`) mean the documents of the
//! prefix the game is in here. Agents up to 0.3.23 called the files behind plain Wine's link so; but a
//! native game has its saves in the home's documents, too, and a PC can have both. Decided once for all
//! names of a version, from the names and from where the game's saves are here.

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

use spielstand_core::portable::{Anchors, documents};

use crate::{anchored, disk::real_path, engine::Scanner, prefixes, targets};

/// A game on this PC, for working out where the files of a version are.
#[derive(Clone, Copy)]
pub(crate) struct Here<'a> {
    pub scanner: &'a dyn Scanner,
    pub game: &'a str,
    /// The game's prefix here.
    pub prefix: Option<&'a Path>,
    /// The game's saves here (`disk::save_files`), looked up only when they matter.
    pub saves: &'a dyn Fn() -> io::Result<Vec<PathBuf>>,
}

/// The documents of the profile the game uses in `prefix`, wherever a link there leads; `None` if it
/// leads nowhere.
fn documents_of(prefix: &Path, home: &Path) -> Option<PathBuf> {
    let prefix = Some(prefix).filter(|dir| prefixes::is_wine_prefix(dir))?;
    let folder = targets::target_in_prefix(documents::IN_PREFIX, prefix, home)?;
    let is_dangling = folder.is_symlink() && !folder.exists();
    (!is_dangling).then(|| real_path(&folder))
}

/// The real path of `path`, but through the home's documents where those are a link to another disk:
/// by its real path such a file would have no place on another PC.
pub(crate) fn where_it_is(path: &Path, home: &Path) -> PathBuf {
    let real = real_path(path);
    if real.starts_with(real_path(home)) {
        return real;
    }
    let through = documents::NAMES.iter().find_map(|name| {
        let folder = home.join(name);
        let below = real.strip_prefix(real_path(&folder)).ok()?;
        Some(folder.join(below))
    });
    through.unwrap_or(real)
}

/// [`anchored::portable_path`], also for a file that has an anchor only so.
pub(crate) fn portable_path(path: &Path, anchors: &Anchors) -> String {
    let given = anchored::portable_path(path, anchors);
    match given.starts_with('<') {
        true => given,
        false => anchored::portable_path(&where_it_is(path, &anchors.home), anchors),
    }
}

/// Whether the save `file` is in the home's documents, and those are not what `documents` leads to.
fn is_at_home(file: &Path, documents: Option<&Path>, anchors: &Anchors) -> bool {
    let at = where_it_is(file, &anchors.home);
    !documents.is_some_and(|dir| real_path(file).starts_with(dir))
        && documents::folder_of(&anchored::portable_path(&at, anchors)).is_some()
}

/// Whether one of `saves` really lies in the home's documents.
pub(crate) fn has_saves<'a>(saves: impl IntoIterator<Item = &'a Path>, anchors: &Anchors) -> bool {
    saves.into_iter().any(|file| is_at_home(file, None, anchors))
}

/// The folder of the home (`<home>/Dokumente`) that stands for the prefix's documents in `names`. `None`
/// where the home is meant: the version has files in the prefix's documents as well, or the game has
/// saves in the home's here, or it is in no prefix.
pub(crate) fn standing_for_prefix<'n>(
    names: impl Iterator<Item = &'n str> + Clone,
    here: Here<'_>,
) -> io::Result<Option<String>> {
    let folders: BTreeSet<&str> = names.clone().filter_map(documents::folder_of).collect();
    let mut folders = folders.into_iter();
    let (Some(folder), None) = (folders.next(), folders.next()) else {
        return Ok(None);
    };
    if names.clone().any(documents::is_in_prefix) {
        return Ok(None);
    }
    let anchors = here.scanner.anchors();
    // On Windows the home's documents are the ones a prefix has.
    if anchors.windows.is_some() {
        return Ok(Some(folder.to_string()));
    }
    let Some(prefix) = here.prefix else {
        return Ok(None);
    };
    let Some(documents) = documents_of(prefix, &anchors.home) else {
        return Ok(None);
    };
    // A game that was given this prefix gets its saves there, although another one leads to the home's;
    // until it has some there, and the home's are others.
    let own = here.scanner.own_prefix(here.game);
    let is_own = own.is_some_and(|own| real_path(&own) == real_path(prefix));
    let saves = (here.saves)()?;
    let has_own = saves.iter().any(|file| real_path(file).starts_with(&documents));
    let counts = |file: &PathBuf| !is_own || has_own || prefixes::prefix_of(file).is_none();
    let at_home = saves
        .iter()
        .filter(|file| counts(file))
        .any(|file| is_at_home(file, Some(&documents), &anchors));
    Ok((!at_home).then(|| folder.to_string()))
}
