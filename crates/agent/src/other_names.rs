//! The other names the files on this disk have or had. A history can hold one state under several: an
//! agent up to 0.3.23 named the files anew at every look, and the PCs of a conflict each in their own
//! way. A state is recognised by its content hash, which holds the names, so for one that nobody
//! knows under its names the others are tried before it counts as new.

use std::collections::{HashMap, HashSet};

use spielstand_core::{
    pack::{self, Source},
    portable::Anchors,
};
use spielstand_protocol::FileEntry;

use crate::{
    disk::{self, DiskState, Links},
    engine::Scanner,
};

/// The same files, called `names`; `None` if two of them had the same.
fn renamed(disk: &DiskState, names: Vec<String>) -> Option<DiskState> {
    let distinct: HashSet<&String> = names.iter().collect();
    if distinct.len() < names.len() {
        return None;
    }
    let entries: HashMap<&str, &FileEntry> = disk.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let files = disk.sources.iter().zip(&names).map(|(source, name)| {
        Some(FileEntry {
            path: name.clone(),
            ..(*entries.get(source.portable.as_str())?).clone()
        })
    });
    let files = files.collect::<Option<Vec<FileEntry>>>()?;
    let content_hash = (!files.is_empty()).then(|| pack::content_hash(&files));
    let sources = disk.sources.iter().zip(names).map(|(source, portable)| Source {
        portable,
        path: source.path.clone(),
    });
    Some(DiskState {
        sources: sources.collect(),
        files,
        content_hash,
        prefix: disk.prefix.clone(),
    })
}

fn named(scanner: &dyn Scanner, game: &str, disk: &DiskState, ways: &[(Links, bool)]) -> Vec<DiskState> {
    let anchors = scanner.anchors();
    let mut without = anchors.clone();
    without.roots.retain(|(store, _)| store != "games");
    let names = ways.iter().filter_map(|(links, with_game_folders)| {
        let anchors: &Anchors = match with_game_folders {
            true => &anchors,
            false => &without,
        };
        renamed(disk, disk::derived_names(scanner, game, disk, anchors, *links))
    });
    names.collect()
}

/// `disk` as an older agent called its files, the first as it did last; also before the folders for
/// games were set.
pub(crate) fn older_agents(scanner: &dyn Scanner, game: &str, disk: &DiskState) -> Vec<DiskState> {
    named(
        scanner,
        game,
        disk,
        &[(Links::Outside, true), (Links::Outside, false)],
    )
}

/// `disk` under each other name its files may have in a version, one per content hash.
pub(crate) fn of(scanner: &dyn Scanner, game: &str, disk: &DiskState) -> Vec<DiskState> {
    let ways = [
        (Links::Inside, true),
        (Links::Outside, true),
        (Links::Inside, false),
        (Links::Outside, false),
    ];
    let mut seen = HashSet::from([disk.content_hash.clone()]);
    let mut others = named(scanner, game, disk, &ways);
    others.retain(|other| seen.insert(other.content_hash.clone()));
    others
}
