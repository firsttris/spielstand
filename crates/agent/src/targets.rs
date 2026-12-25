//! Where the files of a version go on this device, spelled as they are there.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

use spielstand_core::portable::{self, Anchors, Unplaced};
use spielstand_protocol::{GameProblem, VersionMeta};

use crate::{
    anchored,
    disk::real_path,
    prefixes, say,
    spelling::{self, Unknown},
    unclear::Unclear,
};

/// The user name plain Wine would give a new profile: the home folder's name.
fn linux_user(home: &Path) -> String {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| home.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_else(|| "steamuser".into())
}

/// Where a `<prefix>/…` path goes in `prefix`: into the profile Proton uses, or the only one.
fn target_in_prefix(path: &str, prefix: &Path, home: &Path) -> Option<PathBuf> {
    portable::resolve_in_prefix(path, prefix, &prefixes::wine_users(prefix), &linux_user(home))
}

fn several(places: &[PathBuf]) -> anyhow::Error {
    let candidates = places.iter().map(|p| p.display().to_string()).collect();
    Unclear(GameProblem::SeveralPlaces { candidates }).into()
}

/// The version is from a PC that has a folder in two spellings, this one has it once: the game would
/// read only one of the two.
fn made_twice(folders: &[PathBuf]) -> anyhow::Error {
    let folders: Vec<String> = folders.iter().map(|p| p.display().to_string()).collect();
    let message = say!(
        "dieser Stand hat denselben Ordner in zwei Schreibweisen, hier gibt es ihn einmal: {}; verschiebe auf \
         dem PC, von dem er stammt, den Ordner, den das Spiel nicht benutzt, und sichere dort neu",
        "this version has the same folder in two spellings, here it is there once: {}; on the PC it is from, \
         move away the folder the game does not use and back up again there",
        folders.join(", ")
    );
    Unclear(GameProblem::Failed { message }).into()
}

/// Where a file called after the home's documents is for a game in `prefix`, or on Windows: in the
/// documents there (see `portable::documents`). `None` where it is the home's after all, as for a game
/// that is not in a prefix, or one that has its folder there and none in the prefix.
fn in_own_documents(path: &str, anchors: &Anchors, prefix: Option<&Path>) -> Option<PathBuf> {
    let there = portable::documents::in_prefix(path)?;
    if anchors.windows.is_some() {
        return portable::from_portable(&there, anchors);
    }
    let prefix = prefix.filter(|dir| prefixes::is_wine_prefix(dir))?;
    let there = target_in_prefix(&there, prefix, &anchors.home)?;
    let at_home = portable::from_portable(path, anchors)?;
    let has_folder = |file: &Path| spelling::folder_is_there(prefix, file);
    (has_folder(&there) || !at_home.parent()?.is_dir()).then_some(there)
}

/// Where `path` goes, spelled as the version has it; `prefix` is the prefix of `game` here.
fn as_named(path: &str, game: &str, anchors: &Anchors, prefix: Option<&Path>) -> anyhow::Result<PathBuf> {
    let unplaced = || anyhow::anyhow!("no place for {path} on this device");
    if portable::is_in_save_dir(path) {
        let dir = prefix.ok_or_else(|| anyhow::anyhow!("no save folder for {game} here"))?;
        return portable::resolve_in_save_dir(path, dir).ok_or_else(unplaced);
    }
    if let Some(in_documents) = in_own_documents(path, anchors, prefix) {
        return Ok(in_documents);
    }
    if portable::windows::needs_prefix(path, anchors) {
        let prefix = prefix.ok_or_else(|| anyhow::anyhow!("no Wine prefix for {game} here"))?;
        return target_in_prefix(path, prefix, &anchors.home).ok_or_else(unplaced);
    }
    portable::place(path, anchors).map_err(|e| match e {
        Unplaced::Unknown => unplaced(),
        Unplaced::NotInstalled(place) => Unclear(GameProblem::PlaceMissing { place }).into(),
        Unplaced::Several(places) => several(&places),
    })
}

/// The Wine prefix `path` goes into, by its name alone: it may not be there yet.
fn wine_folder(path: &Path) -> Option<PathBuf> {
    let (prefix, _) = portable::split_at_drive_c(path.to_str()?)?;
    Some(PathBuf::from(prefix))
}

/// `paths`, those in a Wine prefix as they are spelled there; an error says why one is not known.
/// On Windows the system does that itself.
fn spelled(paths: Vec<PathBuf>) -> Vec<Result<PathBuf, Unknown>> {
    let prefixes: BTreeSet<PathBuf> = match cfg!(windows) {
        true => BTreeSet::new(),
        false => paths.iter().filter_map(|p| wine_folder(p)).collect(),
    };
    let mut out: Vec<Result<PathBuf, Unknown>> = paths.iter().cloned().map(Ok).collect();
    for prefix in prefixes {
        let found = spelling::on_disk(&prefix, &paths);
        for ((path, found), out) in paths.iter().zip(found).zip(&mut out) {
            if path.starts_with(&prefix) {
                *out = found;
            }
        }
    }
    out
}

/// Where each file of `meta` goes on this device; `prefix` is the game's prefix here.
pub fn targets(
    meta: &VersionMeta,
    anchors: &Anchors,
    prefix: Option<&Path>,
) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let named = meta
        .files
        .iter()
        .map(|f| as_named(&f.path, &meta.game, anchors, prefix))
        .collect::<anyhow::Result<Vec<PathBuf>>>()?;
    let targets = spelled(named)
        .into_iter()
        .map(|target| {
            let target = target.map_err(|unknown| match unknown {
                Unknown::Several(places) => several(&places),
                Unknown::Twice(folders) => made_twice(&folders),
                Unknown::Unreadable(why) => anyhow::anyhow!(why),
            })?;
            anyhow::ensure!(
                anchored::is_allowed_target(&target, anchors, prefix),
                "refusing to write {}",
                target.display()
            );
            Ok(target)
        })
        .collect::<anyhow::Result<Vec<PathBuf>>>()?;
    refuse_same_file(&targets)?;
    Ok(meta.files.iter().map(|f| f.path.clone()).zip(targets).collect())
}

/// Two names of a version can be one file here, and one would replace the other: `Save` and `save`
/// on Windows, or a folder of the home and the one in a prefix that links to it.
fn refuse_same_file(targets: &[PathBuf]) -> anyhow::Result<()> {
    let mut folders: HashMap<&Path, PathBuf> = HashMap::new();
    let mut seen = HashSet::new();
    let twice = targets.iter().find(|target| {
        let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
            return false;
        };
        let file = folders
            .entry(folder)
            .or_insert_with(|| real_path(folder))
            .join(name);
        !seen.insert(match cfg!(windows) {
            true => PathBuf::from(file.to_string_lossy().to_lowercase()),
            false => file,
        })
    });
    match twice {
        Some(target) => anyhow::bail!(
            "two files of the version have the same name here: {}",
            target.display()
        ),
        None => Ok(()),
    }
}

/// Where the files called `names` are here, as far as they have a clear place. Asked at every look at
/// a game, so of the files in one folder only the first is worked out.
pub(crate) fn places_of<'a>(
    names: &'a [String],
    game: &str,
    anchors: &Anchors,
    prefix: Option<&Path>,
) -> Vec<(&'a str, PathBuf)> {
    let mut folders: HashMap<&str, Option<PathBuf>> = HashMap::new();
    let (named, paths): (Vec<&str>, Vec<PathBuf>) = names
        .iter()
        .filter_map(|name| {
            let (folder, file) = name.rsplit_once('/')?;
            let place = || {
                as_named(name, game, anchors, prefix)
                    .ok()?
                    .parent()
                    .map(Path::to_path_buf)
            };
            let folder = folders.entry(folder).or_insert_with(place).as_ref()?;
            Some((name.as_str(), folder.join(file)))
        })
        .unzip();
    let spelled = spelled(paths).into_iter().map(Result::ok);
    named
        .into_iter()
        .zip(spelled)
        .filter_map(|(n, p)| Some((n, p?)))
        .collect()
}
