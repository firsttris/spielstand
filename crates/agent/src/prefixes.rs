//! Wine prefixes on this device: the ones Laufzeit knows, the ones in the game folders set in the
//! web UI, and the rule that picks a game's prefix when a save has to be written into it.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use spielstand_core::portable;
use spielstand_protocol::GameProblem;

use crate::disk::{in_prefix, real_path};

/// A folder is a Wine prefix when it has `drive_c` and Wine's registry next to it.
pub fn is_wine_prefix(dir: &Path) -> bool {
    dir.join("drive_c").is_dir() && (dir.join("system.reg").is_file() || dir.join("user.reg").is_file())
}

/// The prefix a file lies in, if any.
pub fn prefix_of(path: &Path) -> Option<PathBuf> {
    let text = path.to_str()?;
    let (prefix, _) = portable::split_at_drive_c(text)?;
    let prefix = PathBuf::from(prefix);
    is_wine_prefix(&prefix).then_some(prefix)
}

/// `file` really lies in another prefix than `own`. A file outside every prefix does not, whatever
/// prefix has a link to it: plain Wine's documents are those of the home.
pub(crate) fn is_in_another_prefix(file: &Path, own: &Path) -> bool {
    !in_prefix(file, own) && prefix_of(&real_path(file)).is_some()
}

/// The prefix the saves are in: the one most of them lie in, else the one most reach through a link.
/// What is found outside the prefixes as well is a save of the home, whatever prefix links there.
pub(crate) fn main_of(files: &[PathBuf]) -> Option<PathBuf> {
    let real: Vec<PathBuf> = files.iter().map(|f| real_path(f)).collect();
    let is_outside = |file: &Path| prefix_of(file).is_none();
    let of_the_home: HashSet<&PathBuf> = files
        .iter()
        .zip(&real)
        .filter_map(|(file, real)| is_outside(file).then_some(real))
        .collect();
    let most = |counts: &dyn Fn(&PathBuf) -> bool| {
        let mut found: BTreeMap<PathBuf, usize> = BTreeMap::new();
        let counted = files.iter().zip(&real).filter(|(_, real)| counts(real));
        for prefix in counted.filter_map(|(file, _)| prefix_of(file)) {
            *found.entry(prefix).or_default() += 1;
        }
        found.into_iter().max_by_key(|(_, n)| *n).map(|(p, _)| p)
    };
    most(&|real| !is_outside(real)).or_else(|| most(&|real| !of_the_home.contains(real)))
}

/// The profile folders in `drive_c/users` (`steamuser`, the Linux user name, `Public`).
pub fn wine_users(prefix: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(prefix.join("drive_c/users")) else {
        return vec![];
    };
    let mut users: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    users.sort();
    users
}

/// Every prefix below `folder`, a few levels deep (`Games/<game>/prefix`, `Games/<game>/pfx`,
/// `Games/<game>` itself). A prefix is not searched for further prefixes.
pub fn find_in(folder: &Path, depth: usize) -> Vec<PathBuf> {
    if is_wine_prefix(folder) {
        return vec![folder.to_path_buf()];
    }
    if depth == 0 {
        return vec![];
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return vec![];
    };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .flat_map(|e| find_in(&e.path(), depth - 1))
        .collect();
    found.sort();
    found
}

/// `~/…` from the web UI, relative to this device's home.
pub fn expand_home(folder: &str, home: &Path) -> PathBuf {
    match folder.strip_prefix('~') {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(folder),
    }
}

/// A game in Laufzeit's library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaufzeitGame {
    pub name: String,
    pub prefix: PathBuf,
    /// The game's `.exe`; its folder tells a running game apart.
    pub exe: PathBuf,
}

#[derive(Deserialize)]
struct LaufzeitConfig {
    #[serde(default)]
    games: Vec<LaufzeitEntry>,
}

#[derive(Deserialize)]
struct LaufzeitEntry {
    name: String,
    prefix_path: PathBuf,
    #[serde(default)]
    exe_path: PathBuf,
}

/// Laufzeit's Tauri identifier, and its name until version 0.2 (Prefixr): the folder its
/// `config.json` is in (laufzeit `src-tauri/tauri.conf.json`, `src-tauri/src/migration.rs`).
const IDENTIFIERS: [&str; 2] = ["com.tristan.laufzeit", "com.tristan.prefixr"];

/// The Flatpak's app IDs, new and old (laufzeit `flatpak/io.github.firsttris.Laufzeit.desktop`).
const FLATPAK_IDS: [&str; 2] = ["io.github.firsttris.Laufzeit", "io.github.firsttris.Prefixr"];

/// Where Laufzeit may keep its library, the first that exists counts: every place under the new
/// name before any under the old one, each in the native app's config folder, then the
/// Flatpak's. Laufzeit moves Prefixr's folder on its first start, so the old place counts only
/// until then; a Prefixr folder another install left behind (an AppImage, then the Flatpak)
/// is never moved and must not hide Laufzeit's library.
pub fn laufzeit_configs(config_dir: &Path, home: &Path) -> Vec<PathBuf> {
    let bases: Vec<PathBuf> = std::iter::once(config_dir.to_path_buf())
        .chain(
            FLATPAK_IDS
                .iter()
                .map(|app| home.join(".var/app").join(app).join("config")),
        )
        .collect();
    IDENTIFIERS
        .iter()
        .flat_map(|id| bases.iter().map(move |base| base.join(id).join("config.json")))
        .collect()
}

/// The places of [`laufzeit_configs`] on this device, or the one file set in the environment.
pub fn laufzeit_configs_from_env() -> Vec<PathBuf> {
    let set =
        std::env::var("SPIELSTAND_LAUFZEIT_CONFIG").or_else(|_| std::env::var("SPIELSTAND_PREFIXR_CONFIG"));
    if let Ok(path) = set {
        return vec![PathBuf::from(path)];
    }
    match (dirs::config_dir(), dirs::home_dir()) {
        (Some(config), Some(home)) => laufzeit_configs(&config, &home),
        _ => Vec::new(),
    }
}

/// The games of Laufzeit's library; `None` when Laufzeit is not set up here.
pub fn laufzeit_games(config: &Path) -> Option<Vec<LaufzeitGame>> {
    let text = std::fs::read_to_string(config).ok()?;
    let parsed: LaufzeitConfig = serde_json::from_str(&text).ok()?;
    Some(
        parsed
            .games
            .into_iter()
            .map(|g| LaufzeitGame {
                name: g.name,
                prefix: g.prefix_path,
                exe: g.exe_path,
            })
            .collect(),
    )
}

/// What is known on this device when a version of a game has to be written into a prefix.
#[derive(Clone, Debug, Default)]
pub struct Candidates {
    /// The prefix the game's saves are in right now.
    pub current: Option<PathBuf>,
    /// The choice made in the web UI.
    pub chosen: Option<PathBuf>,
    /// Where the version's own prefix would be on this device, if that folder is a prefix.
    pub hinted: Option<PathBuf>,
    /// Prefixes of Laufzeit games with the same title.
    pub laufzeit: Vec<PathBuf>,
}

/// The prefix a game is assigned to: the choice in the web UI, else the one prefix Laufzeit
/// has for that title. An assignment beats where saves happen to lie: an old prefix the game
/// moved out of can still hold an old save.
pub fn assigned(chosen: Option<PathBuf>, laufzeit: &[PathBuf]) -> Option<PathBuf> {
    chosen.or_else(|| {
        let mut distinct = laufzeit.to_vec();
        distinct.sort();
        distinct.dedup();
        (distinct.len() == 1).then(|| distinct.remove(0))
    })
}

/// Picks the prefix for a game, in the order: its assigned prefix (see [`assigned`]), where its
/// saves are, the version's own place. More than one Laufzeit candidate and nothing else to go
/// by is a question for the web UI, never a guess.
pub fn choose(c: Candidates) -> Result<PathBuf, GameProblem> {
    if let Some(p) = assigned(c.chosen, &c.laufzeit).or(c.current).or(c.hinted) {
        return Ok(p);
    }
    let mut laufzeit = c.laufzeit;
    laufzeit.sort();
    laufzeit.dedup();
    match laufzeit.len() {
        0 => Err(GameProblem::NoPrefix),
        _ => Err(GameProblem::SeveralPrefixes {
            candidates: laufzeit.iter().map(|p| p.display().to_string()).collect(),
        }),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    pub fn make_prefix(dir: &Path, users: &[&str]) {
        for u in users {
            std::fs::create_dir_all(dir.join("drive_c/users").join(u)).unwrap();
        }
        std::fs::create_dir_all(dir.join("drive_c")).unwrap();
        std::fs::write(dir.join("system.reg"), "WINE REGISTRY Version 2\n").unwrap();
    }

    #[test]
    fn finds_prefixes_in_a_games_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let games = tmp.path().join("Games");
        make_prefix(&games.join("Hades/prefix"), &["steamuser"]);
        make_prefix(&games.join("Elden Ring/pfx"), &["steamuser"]);
        make_prefix(&games.join("Witcher"), &["tristan"]);
        std::fs::create_dir_all(games.join("NotAGame/data")).unwrap();
        std::fs::create_dir_all(games.join(".hidden/prefix/drive_c")).unwrap();
        assert_eq!(
            find_in(&games, 3),
            vec![
                games.join("Elden Ring/pfx"),
                games.join("Hades/prefix"),
                games.join("Witcher"),
            ]
        );
    }

    #[test]
    fn a_file_knows_its_prefix() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("Hades/prefix");
        make_prefix(&prefix, &["steamuser"]);
        let save = prefix.join("drive_c/users/steamuser/AppData/x.sav");
        assert_eq!(prefix_of(&save), Some(prefix.clone()));
        assert_eq!(
            prefix_of(&tmp.path().join("other/drive_c/x")),
            None,
            "not a prefix"
        );
        assert_eq!(wine_users(&prefix), vec!["steamuser".to_string()]);
    }

    #[test]
    fn reads_laufzeit_library() {
        let tmp = tempfile::tempdir().unwrap();
        let config = tmp.path().join("config.json");
        std::fs::write(
            &config,
            r#"{"runners_dir":"/x","prefixes":[{"path":"/g/Hades/prefix"}],
               "games":[{"id":"8f1c","name":"Hades","exe_path":"/g/Hades/Hades.exe",
                         "prefix_path":"/g/Hades/prefix","runner_id":"ge-proton","notes":""}]}"#,
        )
        .unwrap();
        assert_eq!(
            laufzeit_games(&config),
            Some(vec![LaufzeitGame {
                name: "Hades".into(),
                prefix: "/g/Hades/prefix".into(),
                exe: "/g/Hades/Hades.exe".into(),
            }])
        );
        assert_eq!(laufzeit_games(&tmp.path().join("missing.json")), None);
    }

    #[test]
    fn laufzeit_is_looked_for_under_its_new_name_first() {
        let configs = laufzeit_configs(Path::new("/h/.config"), Path::new("/h"));
        let flatpak =
            |app: &str, id: &str| PathBuf::from(format!("/h/.var/app/{app}/config/{id}/config.json"));
        assert_eq!(
            configs,
            vec![
                PathBuf::from("/h/.config/com.tristan.laufzeit/config.json"),
                flatpak("io.github.firsttris.Laufzeit", "com.tristan.laufzeit"),
                flatpak("io.github.firsttris.Prefixr", "com.tristan.laufzeit"),
                PathBuf::from("/h/.config/com.tristan.prefixr/config.json"),
                flatpak("io.github.firsttris.Laufzeit", "com.tristan.prefixr"),
                flatpak("io.github.firsttris.Prefixr", "com.tristan.prefixr"),
            ]
        );
    }

    #[test]
    fn the_prefix_is_chosen_in_a_fixed_order() {
        let p = |s: &str| Some(PathBuf::from(s));
        let all = Candidates {
            current: p("/current"),
            chosen: p("/chosen"),
            hinted: p("/hinted"),
            laufzeit: vec!["/laufzeit".into()],
        };
        assert_eq!(choose(all.clone()), Ok("/chosen".into()));
        assert_eq!(
            choose(Candidates {
                chosen: None,
                ..all.clone()
            }),
            Ok("/laufzeit".into()),
            "the game's own Laufzeit prefix, not an old one that still holds a save"
        );
        assert_eq!(
            choose(Candidates {
                chosen: None,
                laufzeit: vec!["/a".into(), "/b".into()],
                ..all.clone()
            }),
            Ok("/current".into()),
            "Laufzeit is unsure: where the saves are"
        );
        assert_eq!(
            choose(Candidates {
                current: None,
                chosen: None,
                laufzeit: vec![],
                ..all.clone()
            }),
            Ok("/hinted".into())
        );
        assert_eq!(
            choose(Candidates {
                laufzeit: vec!["/a".into(), "/a".into()],
                ..Default::default()
            }),
            Ok("/a".into())
        );
        assert_eq!(choose(Candidates::default()), Err(GameProblem::NoPrefix));
        assert_eq!(
            choose(Candidates {
                laufzeit: vec!["/b".into(), "/a".into()],
                ..Default::default()
            }),
            Err(GameProblem::SeveralPrefixes {
                candidates: vec!["/a".into(), "/b".into()]
            })
        );
    }

    #[test]
    fn home_folders_from_the_web_ui_expand() {
        let home = Path::new("/home/deck");
        assert_eq!(expand_home("~/Games", home), PathBuf::from("/home/deck/Games"));
        assert_eq!(expand_home("~", home), PathBuf::from("/home/deck"));
        assert_eq!(
            expand_home("/run/media/SD/Games", home),
            PathBuf::from("/run/media/SD/Games")
        );
    }
}
