//! Looking through the whole manifest with the folder listings (`listings`) finds exactly what
//! the lookup without them finds, and what Ludusavi's own scan finds (and in a prefix also what it
//! passes over because the folder is there in two spellings), on random disks: Proton
//! prefixes spelled in any case, games found by the launcher scan, a Steam shortcut, custom games
//! and a bare Wine prefix.
//!
//! One test in its own binary: it points `HOME` at a folder of its own before anything reads it
//! (Steam and its shortcuts are found there).

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use ludusavi::{
    path::StrictPath,
    resource::{
        config::{self, BackupFilter, Integration, Root, ToggledPaths, ToggledRegistry},
        manifest::{Manifest, Store},
    },
    scan::{Launchers, SteamShortcuts, TitleFinder, scan_game_for_backup},
};
use proptest::{prelude::*, sample::Index};
use spielstand_agent::{
    listings::Listings,
    lookup::{Lookup, Wine},
};

const USER: &str = "12345678";
/// A Steam shortcut's id; no byte is 1 or 2, which the shortcut parser takes for a field.
const SHORTCUT_ID: u32 = 0x8a8b_8c8d;
const IDS: &[u32] = &[10, 20, 1_234_560, SHORTCUT_ID];
const FOLDERS: &[&str] = &["Maker", "maker", "MAKER", "Studio X", "Other"];
const INSTALL_DIRS: &[&str] = &["Game One", "game-two", "Third"];
const COMMON: &[&str] = &["Game One", "Game Two", "third", "Unrelated"];

/// What a game's manifest entry can name; `{F}` is one of `FOLDERS`.
const PATHS: &[&str] = &[
    "<winAppData>/{F}",
    "<winAppData>/{F}/*.sav",
    "<winAppData>/*/{F}",
    "<winDocuments>/My Games/{F}",
    "<winLocalAppData>/{F}/<storeUserId>",
    "<winLocalAppDataLow>/{F}",
    "<home>/Saved Games/{F}",
    "<home>/.config/{F}",
    "<xdgConfig>/{F}",
    "<xdgData>/{F}",
    "<base>/saves",
    "<base>/{F}/*.sav",
    "<root>/<game>/saves",
    "<winProgramData>/{F}",
];

/// Where a save can be on the disk; `{H}` is the home, `{S}` the Steam root, `{I}` one of
/// `IDS`, `{F}` one of `FOLDERS`, `{C}` one of `COMMON`.
const FILES: &[&str] = &[
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/AppData/Roaming/{F}/a.sav",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/appdata/roaming/{F}/b.sav",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/Application Data/{F}/c.sav",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/Documents/My Games/{F}/d",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/My Documents/my games/{F}/e",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/AppData/Local/{F}/77/f",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/AppData/LocalLow/{F}/g",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/users/steamuser/Saved Games/{F}/h",
    "{S}/steamapps/compatdata/{I}/pfx/drive_c/ProgramData/{F}/i",
    "{S}/steamapps/compatdata/{I}/pfx/system.reg",
    "{S}/userdata/{U}/{I}/remote/{F}.sav",
    "{S}/userdata/{U}/760/remote/{I}/screenshots/shot.jpg",
    "{S}/steamapps/common/{C}/saves/j",
    "{S}/steamapps/common/{C}/{F}/k.sav",
    "{H}/Games/pfx/drive_c/users/steamuser/AppData/Roaming/{F}/l.sav",
    "{H}/Games/pfx/drive_c/users/tris/appdata/roaming/{F}/m",
    "{H}/Games/pfx/drive_c/users/steamuser/Documents/My Games/{F}/n",
    "{H}/Games/pfx/{C}/saves/o",
    "{H}/.config/{F}/p",
    "{H}/.local/share/{F}/q",
    "{H}/Shortcut Game/saves/r",
    "{H}/Custom/{F}/s.sav",
];

fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap().keep();
        // SAFETY: the only test in this binary sets it before it starts any thread or reads it.
        unsafe {
            std::env::set_var("HOME", &dir);
            for var in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "SNAP_USER_DATA"] {
                std::env::remove_var(var);
            }
        }
        dir
    })
}

fn steam() -> PathBuf {
    home().join(".steam/steam")
}

#[derive(Clone, Debug)]
struct GameSpec {
    id: Option<Index>,
    install_dir: Option<Index>,
    paths: Vec<(Index, Index)>,
}

#[derive(Clone, Debug)]
struct Disk {
    games: Vec<GameSpec>,
    files: Vec<(Index, Index, Index, Index)>,
    custom_folder: Index,
}

fn game_spec() -> impl Strategy<Value = GameSpec> {
    (
        proptest::option::of(any::<Index>()),
        proptest::option::of(any::<Index>()),
        prop::collection::vec((any::<Index>(), any::<Index>()), 1..4),
    )
        .prop_map(|(id, install_dir, paths)| GameSpec {
            id,
            install_dir,
            paths,
        })
}

fn disk() -> impl Strategy<Value = Disk> {
    (
        prop::collection::vec(game_spec(), 1..6),
        prop::collection::vec(
            (any::<Index>(), any::<Index>(), any::<Index>(), any::<Index>()),
            0..16,
        ),
        any::<Index>(),
    )
        .prop_map(|(games, files, custom_folder)| Disk {
            games,
            files,
            custom_folder,
        })
}

fn put(path: &Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"save").unwrap();
}

/// A `shortcuts.vdf` with one shortcut, as `steamlocate` reads it (`src/shortcut.rs`).
fn shortcut(name: &str, start_dir: &Path) -> Vec<u8> {
    let mut out = b"\0shortcuts\0\0\0\x02appid\0".to_vec();
    out.extend(SHORTCUT_ID.to_le_bytes());
    for (field, value) in [
        ("AppName", name.to_string()),
        ("Exe", "\"/usr/bin/true\"".to_string()),
        ("StartDir", format!("\"{}\"", start_dir.display())),
    ] {
        out.push(1);
        out.extend(field.as_bytes());
        out.push(0);
        out.extend(value.as_bytes());
        out.push(0);
    }
    out.extend(b"\x08\x08\x08\x08");
    out
}

fn lay_out(disk: &Disk) {
    let home = home();
    for entry in std::fs::read_dir(home).unwrap().flatten() {
        std::fs::remove_dir_all(entry.path()).unwrap();
    }
    std::fs::create_dir_all(steam().join("steamapps/common")).unwrap();
    std::fs::create_dir_all(home.join("Games/pfx/dosdevices")).unwrap();
    let config = steam().join(format!("userdata/{USER}/config"));
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("shortcuts.vdf"),
        shortcut("Shortcut Game", &home.join("Shortcut Game")),
    )
    .unwrap();
    for (file, id, folder, common) in &disk.files {
        let path = file
            .get(FILES)
            .replace("{H}", &home.to_string_lossy())
            .replace("{S}", &steam().to_string_lossy())
            .replace("{U}", USER)
            .replace("{I}", &id.get(IDS).to_string())
            .replace("{F}", folder.get(FOLDERS))
            .replace("{C}", common.get(COMMON));
        put(Path::new(&path));
    }
}

fn manifest(disk: &Disk) -> Manifest {
    let mut yaml = String::new();
    let mut entry = |name: &str, spec: &GameSpec| {
        yaml += &format!("{name:?}:\n  files:\n");
        for (path, folder) in &spec.paths {
            let path = path.get(PATHS).replace("{F}", folder.get(FOLDERS));
            yaml += &format!("    {path:?}: {{}}\n");
        }
        if let Some(id) = &spec.id {
            yaml += &format!("  steam: {{ id: {} }}\n", id.get(IDS));
        }
        if let Some(dir) = &spec.install_dir {
            yaml += &format!("  installDir: {{ {:?}: {{}} }}\n", dir.get(INSTALL_DIRS));
        }
    };
    for (i, spec) in disk.games.iter().enumerate() {
        entry(&format!("Game {i}"), spec);
    }
    entry("Shortcut Game", &disk.games[0]);
    let mut manifest: Manifest = serde_yaml::from_str(&yaml).unwrap();
    let custom = home().join("custom").join(disk.custom_folder.get(FOLDERS));
    manifest.add_custom_game(config::CustomGame {
        name: "Custom Game".to_string(),
        integration: Integration::Override,
        files: vec![format!("{}/*.sav", custom.display())],
        ..Default::default()
    });
    manifest.add_custom_game(config::CustomGame {
        name: "Game 0".to_string(),
        integration: Integration::Extend,
        files: vec![format!(
            "{}/Custom/{}",
            home().display(),
            disk.custom_folder.get(FOLDERS)
        )],
        ..Default::default()
    });
    manifest
}

fn ludusavi_finds(
    name: &str,
    game: &ludusavi::resource::manifest::Game,
    roots: &[Root],
    app_dir: &StrictPath,
    launchers: &Launchers,
    shortcuts: &SteamShortcuts,
) -> BTreeSet<PathBuf> {
    scan_game_for_backup(
        game,
        name,
        roots,
        app_dir,
        launchers,
        &BackupFilter::default(),
        None,
        &ToggledPaths::default(),
        &ToggledRegistry::default(),
        None,
        &[],
        false,
        shortcuts,
        false,
    )
    .found_files
    .keys()
    .map(|p| p.as_std_path_buf().unwrap())
    .collect()
}

/// `look` with the other spellings of the folders on the way to `file` out of the way.
fn only_spelling<T>(file: &Path, look: impl FnOnce() -> T) -> T {
    let mut hidden = vec![];
    for path in file.ancestors().take_while(|p| *p != home()) {
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        for other in std::fs::read_dir(path.parent().unwrap()).unwrap().flatten() {
            let is_other = other.path() != path && other.file_name().to_string_lossy().to_lowercase() == name;
            if is_other {
                let away = other.path().with_file_name(format!("hidden {}", hidden.len()));
                std::fs::rename(other.path(), &away).unwrap();
                hidden.push((away, other.path()));
            }
        }
    }
    let seen = look();
    for (away, back) in hidden.into_iter().rev() {
        std::fs::rename(away, back).unwrap();
    }
    seen
}

fn check(disk: &Disk) -> Result<usize, TestCaseError> {
    lay_out(disk);
    let manifest = manifest(disk);
    let roots = vec![
        Root::new(steam().to_string_lossy().to_string(), Store::Steam),
        Root::new(home().to_string_lossy().to_string(), Store::OtherHome),
        Root::new(
            home().join("Games/pfx").to_string_lossy().to_string(),
            Store::OtherWine,
        ),
    ];
    let app_dir = StrictPath::from(home().join("app"));
    let finder = TitleFinder::new(&Default::default(), &manifest, Default::default());
    let names: Vec<String> = manifest.0.keys().cloned().collect();
    let launchers = Launchers::scan(&roots, &manifest, &names, &finder, None);
    let shortcuts = SteamShortcuts::scan(&finder);
    // On Windows Ludusavi asks the registry where Steam is.
    #[cfg(unix)]
    prop_assert_eq!(shortcuts.get("Shortcut Game").map(|s| s.id), Some(SHORTCUT_ID));
    let (filter, ignored) = (BackupFilter::default(), ToggledPaths::default());
    let wine = Wine::of(&roots, manifest.0.values());
    let shared = Listings::default();
    let plain = Lookup {
        roots: &roots,
        app_dir: &app_dir,
        launchers: &launchers,
        filter: &filter,
        ignored: &ignored,
        steam_shortcuts: &shortcuts,
        wine: &wine,
        listings: None,
    };
    let mut found = 0;
    for (name, game) in &manifest.0 {
        let ours: BTreeSet<PathBuf> = plain.files(name, game).unwrap().into_iter().collect();
        let own = Listings::default();
        for listings in [&shared, &own] {
            let indexed = Lookup {
                listings: Some(listings),
                ..plain
            };
            let indexed: BTreeSet<PathBuf> = indexed.files(name, game).unwrap().into_iter().collect();
            prop_assert_eq!(&indexed, &ours, "{}", name);
        }
        let theirs = ludusavi_finds(name, game, &roots, &app_dir, &launchers, &shortcuts);
        prop_assert!(theirs.is_subset(&ours), "{}: {:?} {:?}", name, theirs, ours);
        // Ludusavi looks into one spelling of a folder in a prefix; a file in another one is found if
        // it would be found there on its own.
        for more in ours.difference(&theirs) {
            let alone = only_spelling(more, || {
                ludusavi_finds(name, game, &roots, &app_dir, &launchers, &shortcuts)
            });
            prop_assert!(alone.contains(more), "{}: {:?}", name, more);
            prop_assert!(more.iter().any(|part| part == "drive_c"), "{}: {:?}", name, more);
        }
        found += ours.len();
    }
    Ok(found)
}

#[test]
fn the_listings_find_what_the_plain_lookup_and_ludusavi_find() {
    home();
    let found = std::sync::atomic::AtomicUsize::new(0);
    proptest!(ProptestConfig::with_cases(96), |(disk in disk())| {
        found.fetch_add(check(&disk)?, std::sync::atomic::Ordering::Relaxed);
    });
    assert!(found.into_inner() > 0, "the disks had saves to find");
}
