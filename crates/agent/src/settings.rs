//! What the server decides for this device (modes, game folders, prefix choices), kept on disk
//! so an agent that starts without the server still knows it, and where saves can be found.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use spielstand_protocol::{AgentSettings, SaveMode};

use crate::{
    config::Dirs,
    engine::{Scanner, normalize_title},
    prefixes::{self, LaufzeitGame},
};

/// Where this agent looks for other programs' data; `None` turns a source off (tests).
#[derive(Clone, Debug, Default)]
pub struct Sources {
    /// Where Laufzeit's library may be, the first that exists counts; looked up on every read,
    /// as Laufzeit moves Prefixr's on its first start.
    pub laufzeit_configs: Vec<PathBuf>,
    pub stellwerk_dir: Option<PathBuf>,
}

impl Sources {
    pub fn from_env() -> Self {
        Self {
            laufzeit_configs: prefixes::laufzeit_configs_from_env(),
            stellwerk_dir: crate::foreign::stellwerk_dir(),
        }
    }

    pub fn laufzeit_games(&self) -> Option<Vec<LaufzeitGame>> {
        self.laufzeit_configs
            .iter()
            .find_map(|c| prefixes::laufzeit_games(c))
    }

    /// Laufzeit's library is there, but makes no sense (it may be written right now).
    pub fn is_laufzeit_unreadable(&self) -> bool {
        self.laufzeit_configs.iter().any(|c| c.exists()) && self.laufzeit_games().is_none()
    }

    pub fn stellwerk_installed(&self) -> bool {
        self.stellwerk_dir
            .as_deref()
            .is_some_and(crate::foreign::stellwerk_installed)
    }
}

fn file(dirs: &Dirs) -> PathBuf {
    dirs.data.join("settings.json")
}

pub fn load(dirs: &Dirs) -> AgentSettings {
    std::fs::read_to_string(file(dirs))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(dirs: &Dirs, settings: &AgentSettings) -> anyhow::Result<()> {
    std::fs::create_dir_all(&dirs.data)?;
    let tmp = file(dirs).with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(settings)?)?;
    std::fs::rename(tmp, file(dirs))?;
    Ok(())
}

/// `settings` with what was chosen for a renamed game under the name it goes by now. A choice for that
/// name itself counts first; of two others, *Back up only*: no disk may be written because of a name.
pub fn under_names(settings: AgentSettings, goes_by: impl Fn(&str) -> String) -> AgentSettings {
    let of_others = |name: &String| goes_by(name) != *name;
    let (others, mut game_modes): (BTreeMap<_, _>, BTreeMap<_, _>) = settings
        .game_modes
        .into_iter()
        .partition(|(name, _)| of_others(name));
    let (backed_up, synced): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|(_, mode)| *mode == SaveMode::Backup);
    for (name, mode) in backed_up.into_iter().chain(synced) {
        game_modes.entry(goes_by(&name)).or_insert(mode);
    }
    let (others, mut prefix_choices): (BTreeMap<_, _>, BTreeMap<_, _>) = settings
        .prefix_choices
        .into_iter()
        .partition(|(name, _)| of_others(name));
    for (name, prefix) in others {
        prefix_choices.entry(goes_by(&name)).or_insert(prefix);
    }
    AgentSettings {
        game_modes,
        prefix_choices,
        proposed_games: settings.proposed_games.iter().map(|g| goes_by(g)).collect(),
        ..settings
    }
}

pub fn mode_of(settings: &AgentSettings, game: &str) -> SaveMode {
    settings
        .game_modes
        .get(game)
        .copied()
        .unwrap_or(settings.default_mode)
}

/// A custom game this device proposed: only backed up here until it is taken over.
pub fn is_proposed(settings: &AgentSettings, game: &str) -> bool {
    settings.proposed_games.iter().any(|g| g == game)
}

/// A game the manifest lacks, defined as a custom game (not one that only extends a known one).
pub fn is_custom(settings: &AgentSettings, game: &str) -> bool {
    settings.custom_games.iter().any(|g| g.name == game && !g.extend)
}

pub fn game_folders(settings: &AgentSettings, home: &Path) -> Vec<PathBuf> {
    settings
        .game_folders
        .iter()
        .map(|f| prefixes::expand_home(f, home))
        .collect()
}

/// Every Wine prefix Laufzeit knows, the ones chosen in the web UI and every prefix in the game
/// folders.
pub fn wine_prefixes(settings: &AgentSettings, sources: &Sources, home: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = sources
        .laufzeit_games()
        .unwrap_or_default()
        .into_iter()
        .map(|g| g.prefix)
        .chain(
            settings
                .prefix_choices
                .values()
                .map(|p| prefixes::expand_home(p, home)),
        )
        .filter(|p| prefixes::is_wine_prefix(p))
        .collect();
    for folder in game_folders(settings, home) {
        found.extend(prefixes::find_in(&folder, 3));
    }
    found.sort();
    found.dedup();
    found
}

/// The prefix chosen for `game` in the web UI (for a Switch game, the save folder of one of its
/// emulators). Also one that is not there now, e.g. on a drive that is not mounted: no other one
/// takes its place meanwhile.
pub fn chosen_prefix(settings: &AgentSettings, game: &str, home: &Path) -> Option<PathBuf> {
    settings
        .prefix_choices
        .get(game)
        .map(|p| prefixes::expand_home(p, home))
}

/// The prefixes of the Laufzeit games that are `game`: by the manifest's title, or the same
/// name written differently. Also those that are not there now (see [`chosen_prefix`]).
pub fn laufzeit_prefixes(games: &[LaufzeitGame], scanner: &dyn Scanner, game: &str) -> Vec<PathBuf> {
    let wanted = normalize_title(game);
    games
        .iter()
        .filter(|g| {
            scanner.find_title(&g.name).as_deref() == Some(game) || normalize_title(&g.name) == wanted
        })
        .map(|g| g.prefix.clone())
        .collect()
}

/// Each game's assigned prefix (see [`prefixes::assigned`]), by normalized title.
fn own_prefixes(
    scanner: &dyn Scanner,
    settings: &AgentSettings,
    sources: &Sources,
    home: &Path,
) -> BTreeMap<String, PathBuf> {
    let library = sources.laufzeit_games().unwrap_or_default();
    let games: std::collections::BTreeSet<String> = settings
        .prefix_choices
        .keys()
        .cloned()
        .chain(
            library
                .iter()
                .map(|g| scanner.find_title(&g.name).unwrap_or_else(|| g.name.clone())),
        )
        .collect();
    games
        .into_iter()
        .filter_map(|game| {
            let own = prefixes::assigned(
                chosen_prefix(settings, &game, home),
                &laufzeit_prefixes(&library, scanner, &game),
            )?;
            Some((normalize_title(&game), own))
        })
        .collect()
}

/// Adds the custom games of `settings` to the scanner's manifest, points it at the prefixes and
/// game folders, and tells it which prefix is each game's own.
pub fn configure(scanner: &dyn Scanner, settings: &AgentSettings, sources: &Sources, home: &Path) {
    scanner.set_custom_games(&settings.custom_games);
    // Only now: a custom game can take a name that led to another game before.
    let settings = &under_names(settings.clone(), |name| scanner.goes_by(name));
    let own = own_prefixes(scanner, settings, sources, home);
    scanner.configure(
        wine_prefixes(settings, sources, home),
        game_folders(settings, home),
        own,
    );
}
