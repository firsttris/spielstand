//! What the files of a game are called. A version names its files by where they were found on one
//! PC, and the content hash holds these names. Worked out anew from another disk the same file can
//! get another one: the folder is spelled differently in this prefix, a game folder was added since,
//! or a folder in the prefix links to the home. So a file keeps the name it has in the version the
//! disk holds (or, new here, in the server's current one), and only what is new gets a name of
//! its own, in the folders that have one.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use spielstand_core::portable::{self, documents};
use spielstand_protocol::VersionMeta;

use crate::{
    agent::Agent,
    disk::{self, real_path},
    other_names,
    targets::{self, Reading},
};

/// The names in a version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileNames {
    paths: Vec<String>,
}

impl FileNames {
    pub fn of(meta: &VersionMeta) -> Self {
        Self::new(meta.files.iter().map(|f| f.path.clone()))
    }

    pub fn new(paths: impl IntoIterator<Item = String>) -> Self {
        Self {
            paths: paths.into_iter().collect(),
        }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &str> + Clone {
        self.paths.iter().map(String::as_str)
    }
}

/// What this disk's files and folders are called, by their real path.
pub(crate) struct Known<'a> {
    names: BTreeSet<&'a str>,
    files: HashMap<PathBuf, &'a str>,
    folders: HashMap<PathBuf, &'a str>,
    /// Folders that are in the version in another spelling as well.
    twice: HashSet<PathBuf>,
    /// The home's folder the version has instead of the prefix's documents.
    documents: Option<String>,
}

/// A folder inherits its name down to what is new in it, unless that is in a launcher's folder,
/// which is elsewhere on another PC. The game folders are not: another PC may have none.
fn inherits(derived: &str, folder: &str) -> bool {
    let in_launcher = derived.starts_with("<root:") && !derived.starts_with("<root:games>");
    // A full path is of this PC only, and what is above it can be anything.
    let is_full = !folder.starts_with('<') && derived.starts_with('<');
    !is_full && (!in_launcher || folder.starts_with("<root:"))
}

impl<'a> Known<'a> {
    pub(crate) fn on_disk(names: &'a FileNames, reading: &Reading<'_>) -> Self {
        let mut known = Self {
            names: names.paths.iter().map(String::as_str).collect(),
            files: HashMap::new(),
            folders: HashMap::new(),
            twice: HashSet::new(),
            documents: reading.documents.clone(),
        };
        let mut places = targets::places_of(&names.paths, reading);
        // Where the prefix links to the home, a name of the home's documents and one of the prefix's can
        // lead to the same file: it is the home's, and the prefix's save is not here.
        places.sort_by_key(|(name, _)| documents::is_in_prefix(name));
        for (name, path) in places {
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
        let mut spellings: HashMap<String, Vec<&PathBuf>> = HashMap::new();
        for folder in known.folders.keys() {
            let name = folder.to_string_lossy().to_lowercase();
            spellings.entry(name).or_default().push(folder);
        }
        let twice = spellings.into_values().filter(|folders| folders.len() > 1);
        known.twice = twice.flatten().cloned().collect();
        known
    }

    /// Whether a version has files in `folder`, a real path.
    pub(crate) fn has_folder(&self, folder: &Path) -> bool {
        self.folders.contains_key(folder)
    }

    /// Whether `file`, a real path, is in a folder the version has in several spellings.
    pub(crate) fn has_in_two_spellings(&self, file: &Path) -> bool {
        !self.twice.is_empty() && file.ancestors().any(|folder| self.twice.contains(folder))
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
        // One way of naming per version: with the prefix's documents beside the home's, the home's
        // would no longer stand for those.
        let named = named.unwrap_or(derived);
        let at_home = self
            .documents
            .as_deref()
            .and_then(|folder| documents::to_home(&named, folder));
        at_home.unwrap_or(named)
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
        match (self.names_in(wanted).await, &base) {
            (Ok(names), _) => self.store.set_file_names(game, wanted, &names).await,
            (Err(e), None) => {
                tracing::debug!("{game}: the names in {wanted}: {e:#}");
                Ok(())
            }
            (Err(e), Some(_)) => {
                tracing::debug!("{game}: the names in {wanted}, told by the disk: {e:#}");
                self.tell_file_names(game).await
            }
        }
    }

    /// Without the server after an update of the agent: nothing noted what the files are called in
    /// the base of `game`. If its hash fits a name an older agent gave them, they have that; if none
    /// fits, the saves changed, and are called as the older agent would until the server is asked.
    async fn tell_file_names(&self, game: &str) -> anyhow::Result<()> {
        let Some(base) = self.store.base(game).await? else {
            return Ok(());
        };
        let (agent, name) = (self.clone(), game.to_string());
        let looked = tokio::task::spawn_blocking(move || {
            let scanner = agent.scanner.as_ref();
            let disk = disk::read(scanner, &name, &FileNames::default())?;
            let older = other_names::older_agents(scanner, &name, &disk);
            anyhow::Ok(std::iter::once(disk).chain(older).collect::<Vec<_>>())
        });
        // Why the disk is not clear says the flow that asks for the names, when it reads it.
        let Ok(states) = looked.await? else { return Ok(()) };
        let of = |disk: &disk::DiskState| FileNames::new(disk.files.iter().map(|f| f.path.clone()));
        let is_base = |disk: &&disk::DiskState| disk.content_hash.as_ref() == Some(&base.content_hash);
        match (states.iter().find(is_base), states.get(1)) {
            (Some(disk), _) => self.store.set_file_names(game, &base.version, &of(disk)).await,
            (None, Some(older)) => self.store.set_file_names(game, "", &of(older)).await,
            (None, None) => Ok(()),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use spielstand_core::portable::Anchors;

    use super::*;
    use crate::{engine::FakeScanner, home_documents::Here};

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
            let scanner = FakeScanner {
                anchors: self.anchors.clone(),
                ..Default::default()
            };
            let here = Here {
                scanner: &scanner,
                game: "G",
                prefix: Some(&prefix),
                saves: &|| Ok(vec![]),
            };
            let known = Known::on_disk(&names, &Reading::of(names.iter(), here).unwrap());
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
            // A full path in a version says nothing about another folder.
            (
                disk.anchors.home.join("other/a").display().to_string(),
                "saves/a".into(),
                "<home>/saves/a".into(),
                "<home>/saves/a".into(),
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
