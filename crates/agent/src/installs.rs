//! Whether a launcher installed or removed a game since its records were last read. Ludusavi's
//! launcher scan (`Launchers::scan`, `src/scan/launchers.rs`) compares every folder with every
//! game of the manifest: seconds of CPU, too much to repeat on a schedule. What it reads changes
//! when a game is installed, so the times those files and folders last changed tell when to.

use std::{
    path::{Path, PathBuf},
    time::SystemTime,
};

use ludusavi::resource::{config::Root, manifest::Store};

/// When the places a launcher scan reads last changed, in order.
pub type Fingerprint = Vec<(PathBuf, Option<SystemTime>)>;

/// How deep the records of Heroic, Legendary and Lutris lie below their root
/// (`legendaryConfig/legendary/installed.json`).
const RECORD_DEPTH: usize = 3;

fn modified(path: PathBuf) -> (PathBuf, Option<SystemTime>) {
    let at = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    (path, at)
}

fn below(dir: PathBuf, depth: usize) -> impl Iterator<Item = (PathBuf, Option<SystemTime>)> {
    walkdir::WalkDir::new(dir)
        .max_depth(depth)
        .follow_links(true)
        .sort_by_file_name()
        .into_iter()
        .flatten()
        .map(|e| modified(e.into_path()))
}

/// The folders in `dir`, which is all `generic.rs` compares with the games' names; the time of
/// `dir` itself would change with every file made there (it may be the home folder).
fn folders_in(dir: &Path) -> Fingerprint {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut out: Fingerprint = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.path(), None))
        .collect();
    out.sort();
    out
}

/// What the launcher scan reads for `root`: for a launcher with records of its own
/// (`epic.rs`, `faugus.rs`, `heroic.rs`, `legendary.rs`, `lutris.rs` in `src/scan/launchers/`)
/// those records, for every
/// other root the folders where its games are installed (`generic.rs`: `Root::games_path`).
fn of(root: &Root) -> Fingerprint {
    let Ok(path) = root.path().as_std_path_buf() else {
        return vec![];
    };
    match root {
        Root::Faugus(_) => vec![modified(path.join("games.json"))],
        // Epic's new launcher keeps records in its own folder; the old one's root holds the games.
        Root::Epic(_) => {
            let records = ["installations.jsonl", "cache/prod/catalog-cache.json"];
            let mut out: Fingerprint = records.iter().map(|r| modified(path.join(r))).collect();
            out.extend(folders_in(&path));
            out.extend(folders_in(&path.join("compat/compatdata")));
            out
        }
        Root::Heroic(_) => {
            let mut out: Fingerprint = below(path.clone(), RECORD_DEPTH).collect();
            // Heroic also reads Legendary's records next to its own folder (`heroic/legendary.rs`).
            if let Some(parent) = path.parent() {
                out.extend(below(parent.join("legendary"), RECORD_DEPTH));
            }
            out
        }
        Root::Legendary(_) => below(path, RECORD_DEPTH).collect(),
        Root::Lutris(_) => {
            let mut out: Fingerprint = below(path, RECORD_DEPTH).collect();
            if let Some(db) = root.lutris_database().and_then(|d| d.as_std_path_buf().ok()) {
                out.push(modified(db));
            }
            out
        }
        _ => root
            .games_path()
            .as_std_path_buf()
            .map(|games| folders_in(&games))
            .unwrap_or_default(),
    }
}

/// When Steam last wrote the non-Steam games of each of its accounts here.
pub fn shortcuts_written(roots: &[Root]) -> Fingerprint {
    roots
        .iter()
        .filter(|root| root.store() == Store::Steam)
        .filter_map(|root| root.path().as_std_path_buf().ok())
        .flat_map(|steam| folders_in(&steam.join("userdata")))
        .map(|(account, _)| modified(account.join("config/shortcuts.vdf")))
        .collect()
}

/// The fingerprint of all `roots`.
pub fn fingerprint(roots: &[Root]) -> Fingerprint {
    roots
        .iter()
        .filter(|r| !r.is_game_specific())
        .flat_map(of)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_game_folder_changes_the_fingerprint_and_a_file_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let steam = dir.path().join("steam");
        std::fs::create_dir_all(steam.join("steamapps/common/Old/saves")).unwrap();
        let roots = [Root::new(steam.to_string_lossy().to_string(), Store::Steam)];
        let before = fingerprint(&roots);
        std::fs::write(steam.join("steamapps/common/Old/saves/1.sav"), "1").unwrap();
        std::fs::write(steam.join("steamapps/common/notes.txt"), "1").unwrap();
        assert_eq!(fingerprint(&roots), before);
        std::fs::create_dir(steam.join("steamapps/common/New")).unwrap();
        assert_ne!(fingerprint(&roots), before);
    }
}
