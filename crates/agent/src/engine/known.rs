//! What the agent knows of the games: the manifest under the names in use (see `names`), the custom
//! games, and what is derived from them.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, RwLockWriteGuard},
};

use ludusavi::{
    resource::{
        config::{self, Config, Integration},
        manifest::Manifest,
    },
    scan::TitleFinder,
};
use spielstand_protocol::CustomGame;

use super::{
    Ludusavi,
    names::{self, UsedNames},
};
use crate::installs;

pub(super) struct Known {
    pub(super) manifest: Manifest,
    pub(super) title_finder: TitleFinder,
    pub(super) steam_ids: HashMap<u32, String>,
    pub(super) custom: Vec<CustomGame>,
    /// The other names of renamed games → the key.
    pub(super) keys: BTreeMap<String, String>,
}

/// A custom game as Ludusavi's configuration holds it (`src/resource/config.rs`, `CustomGame`);
/// `add_custom_game` in `src/resource/manifest.rs` overrides or extends a known game of the
/// same name.
fn to_ludusavi(game: &CustomGame, keys: &BTreeMap<String, String>) -> config::CustomGame {
    config::CustomGame {
        name: keys.get(&game.name).unwrap_or(&game.name).clone(),
        integration: if game.extend {
            Integration::Extend
        } else {
            Integration::Override
        },
        files: game.files.clone(),
        install_dir: game.install_dir.clone(),
        ..Default::default()
    }
}

/// The other names of the games of `base` → the key; a custom game that extends none is its own.
fn keys_of(base: &Manifest, custom: &[CustomGame], used: &UsedNames) -> BTreeMap<String, String> {
    let own: BTreeSet<String> = custom
        .iter()
        .filter(|g| !g.extend)
        .map(|g| g.name.clone())
        .collect();
    names::keys(base, used, &own)
}

impl Known {
    pub(super) fn new(config: &Config, base: &Manifest, custom: &[CustomGame], used: &UsedNames) -> Self {
        let keys = keys_of(base, custom, used);
        let mut manifest = names::renamed(base.clone(), &keys);
        for game in custom {
            manifest.add_custom_game(to_ludusavi(game, &keys));
        }
        Self {
            title_finder: TitleFinder::new(config, &manifest, Default::default()),
            steam_ids: manifest.map_steam_ids_to_names(),
            manifest,
            custom: custom.to_vec(),
            keys,
        }
    }

    /// The games to look for in the launchers: a name that only leads to another one is none.
    pub(super) fn games(&self) -> Vec<String> {
        let names = self.manifest.0.keys();
        names.filter(|n| !self.keys.contains_key(*n)).cloned().collect()
    }
}

impl Ludusavi {
    /// The manifest, held by the one who learns: for writing, also when it stays as it is.
    fn hold_base(&self) -> RwLockWriteGuard<'_, Manifest> {
        self.base.write().unwrap()
    }

    /// Knows the games of `base` and the `custom` ones from now on. The caller holds `base` for
    /// writing, so what was learned last is what counts.
    fn learn(&self, base: &Manifest, custom: &[CustomGame]) {
        let known = Known::new(&self.config, base, custom, &self.used.read().unwrap());
        let written = installs::shortcuts_written(&self.found_roots());
        self.steam_shortcuts.read(written, &known.title_finder);
        *self.known.write().unwrap() = Arc::new(known);
        self.refresh();
    }

    /// Goes on with another manifest; the custom games and the names in use stay.
    pub fn use_manifest(&self, manifest: Manifest) {
        let mut base = self.hold_base();
        *base = manifest;
        self.learn(&base, &self.known().custom);
    }

    pub(super) fn use_custom_games(&self, games: &[CustomGame]) {
        let base = self.hold_base();
        if self.known().custom != games {
            self.learn(&base, games);
        }
    }

    /// Whether a game goes by another name now.
    pub(super) fn use_names(&self, used: UsedNames) -> bool {
        let base = self.hold_base();
        if *self.used.read().unwrap() == used {
            return false;
        }
        let known = self.known();
        let is_new = keys_of(&base, &known.custom, &used) != known.keys;
        *self.used.write().unwrap() = used;
        if is_new {
            self.learn(&base, &known.custom);
        }
        is_new
    }
}
