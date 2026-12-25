//! What the files of a game are called. A version names its files by where they were found on one
//! PC, and the content hash holds these names. Worked out anew from another disk the same file can
//! get another one: the folder is spelled differently in this prefix, a game folder was added since,
//! or a folder in the prefix links to the home. So a file keeps the name it has in the version the
//! disk holds (or, new here, in the server's current one), and only what is new gets a name of
//! its own, in the folders that have one.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use spielstand_core::portable::{self, Anchors};
use spielstand_protocol::VersionMeta;

use crate::{agent::Agent, disk::real_path, targets};

/// The names in a version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileNames {
    paths: Vec<String>,
    /// For a version that is made anyway: see [`FileNames::renewed`].
    #[serde(skip)]
    renew: bool,
}

impl FileNames {
    pub fn of(meta: &VersionMeta) -> Self {
        Self::new(meta.files.iter().map(|f| f.path.clone()))
    }

    pub fn new(paths: impl IntoIterator<Item = String>) -> Self {
        Self {
            paths: paths.into_iter().collect(),
            renew: false,
        }
    }

    /// The same, but a file in a prefix is not called after the home folder a link leads to, as
    /// agents did before: with that name it has no place in the prefix of another PC. Only for a
    /// new version, as a name alone is no reason for one.
    pub(crate) fn renewed(self) -> Self {
        Self { renew: true, ..self }
    }
}

/// What this disk's files and folders are called, by their real path.
pub(crate) struct Known<'a> {
    names: BTreeSet<&'a str>,
    files: HashMap<PathBuf, &'a str>,
    folders: HashMap<PathBuf, &'a str>,
    renew: bool,
}

/// A folder inherits its name down to what is new in it, unless that is in a launcher's folder,
/// which is elsewhere on another PC. The game folders are not: another PC may have none.
fn inherits(derived: &str, folder: &str) -> bool {
    let in_launcher = derived.starts_with("<root:") && !derived.starts_with("<root:games>");
    !in_launcher || folder.starts_with("<root:")
}

impl<'a> Known<'a> {
    pub(crate) fn on_disk(
        names: &'a FileNames,
        game: &str,
        anchors: &Anchors,
        prefix: Option<&Path>,
    ) -> Self {
        let mut known = Self {
            names: names.paths.iter().map(String::as_str).collect(),
            files: HashMap::new(),
            folders: HashMap::new(),
            renew: names.renew,
        };
        for (name, path) in targets::places_of(&names.paths, game, anchors, prefix) {
            known.files.entry(real_path(&path)).or_insert(name);
            let above = std::iter::successors(name.rsplit_once('/'), |(folder, _)| folder.rsplit_once('/'));
            for ((folder, _), place) in above.zip(path.ancestors().skip(1)) {
                // The anchor itself says nothing about what else is there.
                let is_anchor = !folder.contains('/') || folder.is_empty();
                let real = real_path(place);
                if is_anchor || known.folders.contains_key(&real) {
                    break;
                }
                known.folders.insert(real, folder);
            }
        }
        known
    }

    /// Whether a version has a file of exactly this name.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.names.contains(name)
    }

    /// The name of the file at `path`, which on its own would be called `derived`.
    pub(crate) fn name(&self, path: &Path, derived: String) -> String {
        let real = real_path(path);
        let known = self.files.get(&real).map(|name| name.to_string());
        let named = known.or_else(|| {
            let (folder, name) = real
                .ancestors()
                .skip(1)
                .find_map(|dir| Some((dir, self.folders.get(dir)?)))?;
            let below = real
                .strip_prefix(folder)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            inherits(&derived, name).then(|| normal(&format!("{name}/{below}")))
        });
        let is_old =
            |name: &str| self.renew && portable::is_in_prefix(&derived) && !portable::is_in_prefix(name);
        match named {
            Some(name) if !is_old(&name) => name,
            _ => derived,
        }
    }
}

/// Below `drive_c/users` a folder may be another profile, which has the same names.
fn normal(name: &str) -> String {
    let in_prefix = name
        .strip_prefix(portable::PREFIX)
        .and_then(|rest| rest.strip_prefix('/'));
    match in_prefix {
        Some(rest) => format!("{}/{}", portable::PREFIX, portable::normalize_profile(rest)),
        None => name.to_string(),
    }
}

impl Agent {
    /// The names of `version` of `game`, asked of the server only when this PC does not hold them.
    async fn names_in(&self, version: &str) -> anyhow::Result<FileNames> {
        let pending = self.store.pending().await?;
        if let Some(p) = pending.iter().find(|p| p.meta.id == version) {
            return Ok(FileNames::of(&p.meta));
        }
        Ok(FileNames::of(&self.client.meta(version).await?))
    }

    /// Sees to it that the store knows what the files of `game` are called: as in its base, else as
    /// in `head`, the server's current version. Usually it does; not after an update of the agent,
    /// and not for a game that is new here. Without an answer the names stay as they were.
    pub(crate) async fn learn_file_names(&self, game: &str, head: Option<&str>) -> anyhow::Result<()> {
        let base = self.store.base(game).await?.map(|b| b.version);
        // An empty version: based on nothing the server knows (see `Store::forget_refused`)
        let wanted = match &base {
            Some(version) => Some(version.as_str()).filter(|v| !v.is_empty()),
            None => head,
        };
        let Some(wanted) = wanted else { return Ok(()) };
        if self.store.named_by(game).await?.as_deref() == Some(wanted) {
            return Ok(());
        }
        match self.names_in(wanted).await {
            Ok(names) => self.store.set_file_names(game, wanted, &names).await,
            Err(e) => {
                tracing::debug!("{game}: the names in {wanted}: {e:#}");
                Ok(())
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    struct Disk {
        dir: tempfile::TempDir,
        anchors: Anchors,
    }

    impl Disk {
        fn with(files: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let home = real_path(dir.path()).join("home");
            for file in files {
                let path = home.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, file).unwrap();
            }
            let anchors = Anchors {
                roots: vec![
                    ("steam".into(), home.join("Steam")),
                    ("games".into(), home.join("Games")),
                ],
                home,
                windows: None,
            };
            Self { dir, anchors }
        }

        fn name(&self, names: &[&str], file: &str, derived: &str) -> String {
            let names = FileNames::new(names.iter().map(|n| n.to_string()));
            let prefix = self.anchors.home.join("pfx");
            let known = Known::on_disk(&names, "G", &self.anchors, Some(&prefix));
            assert!(self.dir.path().exists());
            known.name(&self.anchors.home.join(file), derived.into())
        }
    }

    #[test]
    fn a_file_keeps_its_name_and_a_new_one_inherits_its_folders() {
        let docs = "pfx/drive_c/users/t/Documents";
        let disk = Disk::with(&[
            &format!("{docs}/my games/G/a"),
            &format!("{docs}/my games/G/new/b"),
            "Games/x/a",
            "Games/x/b",
            "Steam/x/b",
            "saves/a",
        ]);
        let in_docs = |rest: &str| format!("<prefix>/drive_c/users/<user>/Documents/{rest}");
        for (names, file, derived, expected) in [
            (
                in_docs("My Games/G/a"),
                format!("{docs}/my games/G/a"),
                in_docs("my games/G/a"),
                in_docs("My Games/G/a"),
            ),
            (
                in_docs("My Games/G/a"),
                format!("{docs}/my games/G/new/b"),
                in_docs("my games/G/new/b"),
                in_docs("My Games/G/new/b"),
            ),
            // The game folder was added after the version was made.
            (
                "<home>/Games/x/a".into(),
                "Games/x/a".into(),
                "<root:games>/x/a".into(),
                "<home>/Games/x/a".into(),
            ),
            (
                "<home>/Games/x/a".into(),
                "Games/x/b".into(),
                "<root:games>/x/b".into(),
                "<home>/Games/x/b".into(),
            ),
            // Steam is elsewhere on another PC.
            (
                "<home>/Steam/y".into(),
                "Steam/x/b".into(),
                "<root:steam>/x/b".into(),
                "<root:steam>/x/b".into(),
            ),
            (
                "<home>/other/a".into(),
                "saves/a".into(),
                "<home>/saves/a".into(),
                "<home>/saves/a".into(),
            ),
        ] {
            assert_eq!(disk.name(&[&names], &file, &derived), expected, "{names} {file}");
        }
    }
}
