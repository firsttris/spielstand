//! Every save file once, under a name no other file has that is somewhere else.

use std::{
    collections::{BTreeSet, HashMap, hash_map::Entry},
    path::{Path, PathBuf},
};

use spielstand_core::{
    pack::{self, Source},
    portable,
};

use crate::{
    disk::{in_prefix, real_path},
    engine::Scanner,
    home_documents, prefixes,
};

/// Every real file among `files` once. Of the ways that lead to it, through the game's own prefix
/// comes first, then one outside the prefixes: any prefix can link to the home.
pub(crate) fn files(
    scanner: &dyn Scanner,
    game: &str,
    files: Vec<PathBuf>,
    prefix: Option<&Path>,
) -> Vec<PathBuf> {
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
    let home = scanner.anchors().home;
    let as_it_is = |file: PathBuf| {
        let real = (rank(&file) == 3).then(|| home_documents::where_it_is(&file, &home));
        real.filter(|real| prefixes::prefix_of(real).is_none())
            .unwrap_or(file)
    };
    out.into_iter().map(as_it_is).collect()
}

/// `sources`, but files of different places that got the same name are called by where each is, as
/// `own_name` says. Whatever a version calls them: dropping one of them would lose a save.
pub(crate) fn own_names(sources: Vec<Source>, own_name: impl Fn(&Path) -> String) -> Vec<Source> {
    let mut by_name: HashMap<&str, Vec<&Source>> = HashMap::new();
    for source in &sources {
        by_name.entry(&source.portable).or_default().push(source);
    }
    let shared = by_name.into_iter().filter(|(_, same)| same.len() > 1);
    let mixed: BTreeSet<String> = shared
        .filter(|(_, same)| {
            let places: BTreeSet<String> = same.iter().map(|s| own_name(&s.path).to_lowercase()).collect();
            places.len() > 1
        })
        .map(|(name, _)| name.to_string())
        .collect();
    let named = sources
        .into_iter()
        .map(|source| match mixed.contains(&source.portable) {
            true => Source {
                portable: own_name(&source.path),
                ..source
            },
            false => source,
        });
    named.collect()
}

/// Two names that are one file for a game in a Wine prefix, its own or one in a launcher's folder.
pub(crate) fn is_same_ignoring_case(a: &str, b: &str) -> bool {
    portable::split_at_drive_c(a).is_some() && a.to_lowercase() == b.to_lowercase()
}

pub(crate) fn same_content(a: &Path, b: &Path) -> bool {
    let [a, b] = [a, b].map(pack::sha256_file);
    a.is_ok_and(|a| b.is_ok_and(|b| a == b))
}
