//! Where a game's save files are on this disk: what Ludusavi's `scan_game_for_backup`
//! (`src/scan.rs`) finds, without its SHA-1 of every file, and without trying every path in
//! every Wine prefix (see `wine_index`). The paths themselves come from its `parse_paths`.

// A `StrictPath` hashes and compares its text only, not the canonical path it caches.
#![allow(clippy::mutable_key_type)]

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io,
    ops::ControlFlow,
    path::{Path, PathBuf},
};

use ludusavi::{
    path::StrictPath,
    prelude::SKIP,
    resource::{
        config::{BackupFilter, Root, ToggledPaths},
        manifest::{Game, Os, Store},
    },
    scan::{Launchers, SteamShortcuts, parse_paths},
};

use crate::{
    listings::{Listings, is_drive},
    spelling,
    wine_index::{Where, WineIndex},
};

mod on_the_way;
pub use on_the_way::OddName;
pub(crate) use on_the_way::is_absent;
use on_the_way::{left_out, unreadable};

/// What a lookup needs besides the game.
pub struct Lookup<'a> {
    pub roots: &'a [Root],
    pub app_dir: &'a StrictPath,
    pub launchers: &'a Launchers,
    pub filter: &'a BackupFilter,
    pub ignored: &'a ToggledPaths,
    pub steam_shortcuts: &'a SteamShortcuts,
    pub wine: &'a Wine,
    /// For looking through many games at once: the folders listed so far (see `listings`).
    pub listings: Option<&'a Listings>,
}

/// Folders every Wine prefix may have, whatever is installed in it (Wine, Proton, umu).
const WINE_FOLDERS: &[&str] = &["dosdevices", "shadercache", "gstreamer-1.0", "pfx"];

/// A Wine prefix without a folder of its own next to Wine's: no launcher has games there, so
/// Ludusavi's launcher scan, which compares every folder with every game's name, finds nothing.
pub fn is_bare_prefix(root: &Root) -> bool {
    if root.store() != Store::OtherWine || root.is_game_specific() {
        return false;
    }
    let Some(entries) = root.path().as_std_path_buf().ok().and_then(|p| p.read_dir().ok()) else {
        return false;
    };
    entries
        .map(|e| {
            let e = e.ok()?;
            let name = e.file_name().to_string_lossy().to_string();
            let wines = name.starts_with("drive_") || WINE_FOLDERS.contains(&name.as_str());
            (wines || !e.file_type().ok()?.is_dir()).then_some(())
        })
        .all(|wines| wines.is_some())
}

/// The bare Wine prefixes among the roots (by position), and what is in them.
#[derive(Default)]
pub struct Wine {
    prefixes: Vec<usize>,
    index: WineIndex,
}

impl Wine {
    /// For looking up `games`; the less they need, the less is listed.
    pub fn of<'a>(roots: &[Root], games: impl Iterator<Item = &'a Game>) -> Self {
        let (prefixes, paths): (Vec<usize>, Vec<PathBuf>) = roots
            .iter()
            .enumerate()
            .filter(|(_, root)| is_bare_prefix(root))
            .filter_map(|(i, root)| Some((i, root.path().as_std_path_buf().ok()?)))
            .unzip();
        Self {
            prefixes,
            index: WineIndex::build(&paths, games.flat_map(|g| g.files.keys().map(String::as_str))),
        }
    }
}

type Candidates = HashSet<(StrictPath, Option<bool>)>;

impl Lookup<'_> {
    /// Calls `found` with every save file, and with the error for every folder among them that
    /// cannot be read and every file whose name cannot be stored, until it says to stop.
    pub fn visit(
        &self,
        name: &str,
        game: &Game,
        mut found: impl FnMut(io::Result<PathBuf>) -> ControlFlow<()>,
    ) {
        for (path, case_sensitive) in self.candidates(name, game) {
            if self.filter.is_path_ignored(&path) {
                continue;
            }
            if let Some(listings) = self.listings {
                let pattern = path.render();
                if !listings.may_match(&pattern) {
                    continue;
                }
                if let Some(e) = self.left_out(name, &pattern, case_sensitive)
                    && found(Err(e)).is_break()
                {
                    return;
                }
            }
            let matches = spelling::matches(&path, case_sensitive);
            for matched in matches {
                let visited = match matched {
                    Ok(path) => self.visit_match(name, &StrictPath::from(path.as_path()), &mut found),
                    Err(e) => found(Err(e)),
                };
                if visited.is_break() {
                    return;
                }
            }
        }
    }

    /// Every save file; an error when a folder cannot be read, as its files are not gone.
    pub fn files(&self, name: &str, game: &Game) -> io::Result<Vec<PathBuf>> {
        let refused = self
            .candidates(name, game)
            .iter()
            .filter(|(path, _)| !self.filter.is_path_ignored(path))
            .find_map(|(path, cs)| self.left_out(name, &path.render(), *cs));
        if let Some(e) = refused {
            return Err(e);
        }
        let mut files = BTreeSet::new();
        let mut unreadable = None;
        self.visit(name, game, |file| match file {
            Ok(file) => {
                files.insert(file);
                ControlFlow::Continue(())
            }
            Err(e) => {
                unreadable = Some(e);
                ControlFlow::Break(())
            }
        });
        match unreadable {
            Some(e) => Err(e),
            None => Ok(files.into_iter().collect()),
        }
    }

    /// The error for what the glob `pattern` leaves out without a word (see `on_the_way`).
    fn left_out(&self, name: &str, pattern: &str, case_sensitive: Option<bool>) -> Option<io::Error> {
        let is_absolute = pattern.starts_with('/') || pattern.split('/').next().is_some_and(is_drive);
        let is_excluded = |path: &Path| self.kept(name, &StrictPath::from(path)).is_none();
        is_absolute
            .then(|| {
                left_out(
                    pattern,
                    case_sensitive.unwrap_or(cfg!(target_os = "linux")),
                    is_excluded,
                )
            })
            .flatten()
    }

    fn visit_match(
        &self,
        name: &str,
        matched: &StrictPath,
        found: &mut impl FnMut(io::Result<PathBuf>) -> ControlFlow<()>,
    ) -> ControlFlow<()> {
        if matched.is_file() {
            let kept = self.kept(name, matched).map(Ok);
            return kept.map_or(ControlFlow::Continue(()), found);
        }
        let dir = spelling::as_given(matched);
        if !dir.is_dir() {
            return ControlFlow::Continue(());
        }
        for child in walkdir::WalkDir::new(dir).max_depth(100).follow_links(true) {
            let child = match child {
                Ok(child) => child,
                Err(e) => {
                    if let Some(e) = unreadable(e) {
                        found(Err(e))?;
                    }
                    continue;
                }
            };
            // As Ludusavi: names with a backslash are not supported (on Windows it separates them).
            let odd = cfg!(unix) && child.path().to_string_lossy().contains('\\');
            if odd || !child.file_type().is_file() {
                continue;
            }
            if let Some(file) = self.kept(name, &StrictPath::from(child.path())) {
                found(OddName::of(child.path()).map_or(Ok(file), Err))?;
            }
        }
        ControlFlow::Continue(())
    }

    /// The file's path, unless it is excluded: its real one, but for a file a link leads to out of a
    /// Wine prefix. Where it is in the prefix is what another PC can use.
    fn kept(&self, name: &str, file: &StrictPath) -> Option<PathBuf> {
        let key = file.interpreted().ok()?.rendered();
        let wanted = !self.filter.is_path_ignored(&key) && !self.ignored.is_ignored(name, &key);
        let real = wanted.then(|| key.as_std_path_buf().ok()).flatten()?;
        let is_in_wine = |path: &Path| path.iter().any(|part| part == "drive_c");
        let given = spelling::as_given(file);
        Some(match is_in_wine(&given) && !is_in_wine(&real) {
            true => given,
            false => real,
        })
    }

    fn candidates(&self, name: &str, game: &Game) -> Candidates {
        let mut out = Candidates::new();
        let dummy = Root::new(SKIP, Store::Other);
        self.add_root(&mut out, name, game, &dummy, |_| true);
        let install_dirs: Vec<&str> = std::iter::once(name)
            .chain(game.install_dir.keys().map(String::as_str))
            .collect();
        for root in self.others() {
            self.add_root(&mut out, name, game, root, |_| true);
        }
        let mut by_prefix: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
        for path in game.files.keys() {
            let prefixes = match self.wine.index.places(path, &install_dirs) {
                Where::Everywhere => (0..self.wine.prefixes.len()).collect(),
                Where::Once => (0..self.wine.prefixes.len().min(1)).collect(),
                Where::In(prefixes) => prefixes,
            };
            for prefix in prefixes {
                by_prefix.entry(prefix).or_default().insert(path);
            }
        }
        for (prefix, paths) in by_prefix {
            let root = &self.roots[self.wine.prefixes[prefix]];
            self.add_root(&mut out, name, game, root, |path| paths.contains(path));
        }
        for prefix in self.own_prefixes(name, game) {
            if !game.registry.is_empty() {
                out.insert((prefix.joined("*.reg"), None));
            }
            let root = Root::new(prefix, Store::OtherWine);
            self.add_root(&mut out, name, game, &root, |_| true);
        }
        out
    }

    /// The roots that are not bare Wine prefixes: the only ones with launcher games.
    fn others(&self) -> impl Iterator<Item = &Root> {
        self.roots
            .iter()
            .enumerate()
            .filter(|(i, _)| self.wine.prefixes.binary_search(i).is_err())
            .map(|(_, root)| root)
    }

    /// The prefixes known to be this game's: from the manifest and the launchers.
    fn own_prefixes(&self, name: &str, game: &Game) -> Vec<StrictPath> {
        let mut prefixes: Vec<StrictPath> = game
            .wine_prefix
            .iter()
            .filter(|p| !p.trim().is_empty())
            .map(StrictPath::new)
            .collect();
        for root in self.others() {
            for prefix in self
                .launchers
                .get_game(root, name)
                .filter_map(|g| g.prefix.as_ref())
            {
                let pfx = prefix.joined("pfx");
                prefixes.push(prefix.clone());
                if pfx.exists() {
                    prefixes.push(pfx);
                }
            }
        }
        prefixes
    }

    fn add_root(
        &self,
        out: &mut Candidates,
        name: &str,
        game: &Game,
        root: &Root,
        wanted: impl Fn(&str) -> bool,
    ) {
        if root.path().raw().trim().is_empty() {
            return;
        }
        let ids = game.all_ids();
        let shortcut = self.steam_shortcuts.get(name);
        for (raw, data) in game.files.iter().filter(|(raw, _)| !raw.trim().is_empty()) {
            if !wanted(raw) {
                continue;
            }
            let mut add = |install_dir: Option<&str>, full: Option<&StrictPath>, os: Os| {
                let parsed = parse_paths(
                    raw,
                    data,
                    root,
                    install_dir,
                    full,
                    &ids,
                    self.app_dir,
                    shortcut,
                    os,
                );
                out.extend(parsed.into_iter().map(|(p, cs)| (p, Some(cs))));
            };
            let mut installs = self.launchers.get_game(root, name).peekable();
            if installs.peek().is_none() {
                for dir in std::iter::once(name).chain(game.install_dir.keys().map(String::as_str)) {
                    add(Some(dir), None, Os::HOST);
                }
            }
            for install in installs {
                let full = install.install_dir.as_ref();
                let dir = full.and_then(|dir| root.path().suffix_for(dir));
                add(dir.as_deref(), full, install.platform.unwrap_or(Os::HOST));
            }
        }
        if root.store() == Store::Steam {
            self.add_steam(out, game, root, &ids, shortcut.map(|s| s.id));
        }
    }

    fn add_steam(
        &self,
        out: &mut Candidates,
        game: &Game,
        root: &Root,
        ids: &ludusavi::resource::manifest::IdSet<'_>,
        shortcut: Option<u32>,
    ) {
        let steam = root.path().globbable();
        let basis = self.app_dir.globbable();
        let mut add = |path: String| {
            out.insert((StrictPath::relative(path, Some(basis.clone())), None));
        };
        for id in ids.steam(shortcut) {
            add(format!("{steam}/userdata/*/{id}/remote/"));
            if !self.filter.exclude_store_screenshots {
                add(format!("{steam}/userdata/*/760/remote/{id}/screenshots/*.*"));
            }
            if !game.registry.is_empty() {
                add(format!("{steam}/steamapps/compatdata/{id}/pfx/*.reg"));
            }
        }
    }
}
