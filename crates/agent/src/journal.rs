//! What a load is about to do to a game's files, written down before it does it. A load changes
//! several files and then the game's base; a crash or a power cut in between leaves a mixture that
//! is no version. With this record the next flow, of whichever process, finds that out and settles
//! it (see `settle`), without the server.
//!
//! One file per game, gone once the load is over. Whoever holds the game's lock owns it.

use std::{
    ffi::OsString,
    fs::File,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use spielstand_core::pack::sha256_hex;
use spielstand_protocol::VersionMeta;

use crate::{config::Dirs, store::Base};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Load {
    /// What is loaded.
    pub version: VersionMeta,
    /// What the disk held before, the game's base; `None`: no saves.
    pub previous: Option<VersionMeta>,
    /// Where new files are staged, next to these.
    pub targets: Vec<Place>,
    /// Every file that changes; empty until the disk is touched.
    pub changes: Vec<Change>,
    /// Save files seen before that stay as they are.
    pub left: Vec<Place>,
    /// This load's folder in the trash.
    pub trash: Place,
}

/// One file, by the SHA-256 of its content before and after; `None`: no file.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Change {
    pub place: Place,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Where the file from before goes in the trash; `None`: it is replaced, a version has it.
    pub kept: Option<Place>,
}

/// A path as JSON: text, or bytes when it is no UTF-8 (old saves unpacked from Windows archives).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(pub PathBuf);

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Text(String),
    Bytes(Vec<u8>),
}

impl Serialize for Place {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self.0.to_str() {
            Some(text) => Written::Text(text.into()),
            None => Written::Bytes(self.0.as_os_str().as_bytes().into()),
        }
        .serialize(s)
    }
}

impl<'de> Deserialize<'de> for Place {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self(match Written::deserialize(d)? {
            Written::Text(text) => text.into(),
            Written::Bytes(bytes) => OsString::from_vec(bytes).into(),
        }))
    }
}

impl Load {
    /// Whether this is still about the disk as the agent knows it. A base that moved on since
    /// (an older agent ran in between) says the disk was judged without this record.
    pub fn fits(&self, base: Option<&Base>) -> bool {
        match base {
            None => self.previous.is_none(),
            // An empty hash: the server refused the base's package (`Store::forget_refused`).
            Some(b) => {
                b.content_hash.is_empty()
                    || b.version == self.version.id
                    || self.previous.as_ref().is_some_and(|p| p.id == b.version)
            }
        }
    }
}

fn file_of(dirs: &Dirs, game: &str) -> PathBuf {
    dirs.loads()
        .join(format!("{}.json", &sha256_hex(game.as_bytes())[..32]))
}

/// Makes renames in `dir` survive a power cut.
pub(crate) fn sync_dir(dir: &Path) -> std::io::Result<()> {
    File::open(dir)?.sync_all()
}

/// On the disk for good once this returns.
pub fn write(dirs: &Dirs, load: &Load) -> anyhow::Result<()> {
    let file = file_of(dirs, &load.version.game);
    let new = file.with_extension("new");
    std::fs::create_dir_all(dirs.loads())?;
    std::fs::write(&new, serde_json::to_vec(load)?)?;
    File::open(&new)?.sync_all()?;
    std::fs::rename(&new, &file)?;
    sync_dir(&dirs.loads())?;
    Ok(())
}

pub fn remove(dirs: &Dirs, game: &str) -> anyhow::Result<()> {
    match std::fs::remove_file(file_of(dirs, game)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn parse(file: &Path) -> anyhow::Result<Option<Load>> {
    let text = match std::fs::read(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        text => text?,
    };
    Ok(Some(serde_json::from_slice(&text)?))
}

/// The load of `game` that did not end, if there is one.
pub fn read(dirs: &Dirs, game: &str) -> anyhow::Result<Option<Load>> {
    parse(&file_of(dirs, game))
}

/// The loads that did not end.
fn unfinished(dirs: &Dirs) -> impl Iterator<Item = Load> {
    std::fs::read_dir(dirs.loads())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| parse(&p).ok()?)
}

/// The games with a load that did not end.
pub fn games(dirs: &Dirs) -> Vec<String> {
    unfinished(dirs).map(|load| load.version.game).collect()
}

/// Whether settling a load may take files from `folder` in the trash.
pub fn needs_trash(dirs: &Dirs, folder: &Path) -> bool {
    unfinished(dirs).any(|load| load.trash.0 == folder)
}

/// Whether settling a load may take files from the package of `version`.
pub fn needs_package(dirs: &Dirs, version: &str) -> bool {
    unfinished(dirs).any(|load| load.previous.is_some_and(|p| p.id == version))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_that_is_no_text_comes_back_as_it_was() {
        for bytes in [&b"/home/x/save"[..], b"/home/x/sp\xe4t"] {
            let place = Place(OsString::from_vec(bytes.to_vec()).into());
            let json = serde_json::to_string(&place).unwrap();
            assert_eq!(serde_json::from_str::<Place>(&json).unwrap(), place);
        }
    }
}
