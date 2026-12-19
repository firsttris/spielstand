//! What the agent asks of a disk scanner: `Ludusavi` on a real disk, `FakeScanner` in tests.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use spielstand_core::portable::Anchors;
use spielstand_protocol::CustomGame;

pub trait Scanner: Send + Sync {
    fn anchors(&self) -> Anchors;
    /// The save files of `game` that exist on disk right now.
    fn save_files(&self, game: &str) -> Vec<PathBuf>;
    /// The save files of `game` as found lately, for what needs only the places and runs often.
    /// Never for backing up or writing: files may have come or gone since.
    fn save_places(&self, game: &str) -> Vec<PathBuf> {
        self.save_files(game)
    }
    /// The save files of `game` for deciding what to do, not for what gets packed or written:
    /// during a pass (see `ScanPass`) the folders of the Wine prefixes are listed once for all
    /// games, so a save in a folder made since may be missed until the next pass.
    fn save_files_for_deciding(&self, game: &str) -> Vec<PathBuf> {
        self.save_files(game)
    }
    /// A pass over many games begins (see `ScanPass`).
    fn begin_pass(&self) {}
    /// A pass ends; with the last one, what it shared is forgotten.
    fn end_pass(&self) {}
    /// Every game that has saves on this disk.
    fn games_with_saves(&self) -> Vec<String>;
    /// While a game runs, `games_with_saves` waits between games (the service sets it).
    fn pause(&self, _paused: bool) {}
    /// Steam Cloud syncs this game's saves on its own.
    fn steam_cloud(&self, game: &str) -> bool;
    fn game_for_steam_app(&self, app_id: u32) -> Option<String>;
    /// Installed games and their folders, to recognise running processes.
    fn install_dirs(&self) -> Vec<(String, PathBuf)>;
    /// Games installed here, whether or not they have saves yet.
    fn installed_games(&self) -> std::collections::BTreeSet<String> {
        self.install_dirs().into_iter().map(|(g, _)| g).collect()
    }
    /// Wine prefixes to look into besides the ones launchers know (Prefixr, game folders), the
    /// game folders, which anchor portable paths as `<root:games>`, and each game's own prefix
    /// by normalized title (see `settings::configure`).
    fn configure(
        &self,
        wine_prefixes: Vec<PathBuf>,
        game_folders: Vec<PathBuf>,
        own_prefixes: BTreeMap<String, PathBuf>,
    );
    /// The prefix `game` is assigned to on this device, if any; for a Switch game, its save
    /// folder.
    fn own_prefix(&self, game: &str) -> Option<PathBuf>;
    /// The name to show for a game whose key is not one (a Switch game's title id).
    fn title(&self, _game: &str) -> Option<String> {
        None
    }
    /// For a Switch game: where its save is on this device, or why that is unclear.
    fn emulator_place(
        &self,
        _game: &str,
    ) -> Option<Result<crate::emulators::Place, spielstand_protocol::GameProblem>> {
        None
    }
    /// The Switch games with a save on this device.
    fn emulator_games(&self) -> Vec<String> {
        vec![]
    }
    /// The manifest's name for a title as another program spells it ("ELDEN RING" → "Elden Ring").
    fn find_title(&self, name: &str) -> Option<String>;
    /// The custom games from the settings, added to the manifest.
    fn set_custom_games(&self, _games: &[CustomGame]) {}
    /// The manifest itself (without custom games) has a game of this name.
    fn in_manifest(&self, game: &str) -> bool;
}

/// While it lives, lookups for deciding share one listing of the Wine prefixes: with 185 bare
/// prefixes, listing them took ~5 ms per lookup, and a pass over all games makes two or three per
/// game. Snapshots and writes always look afresh.
pub struct ScanPass(Arc<dyn Scanner>);

impl ScanPass {
    pub fn new(scanner: Arc<dyn Scanner>) -> Self {
        scanner.begin_pass();
        Self(scanner)
    }
}

impl Drop for ScanPass {
    fn drop(&mut self) {
        self.0.end_pass();
    }
}

/// Lower-case letters and digits only: how titles from different programs are compared when
/// the manifest has no better answer.
pub fn normalize_title(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
