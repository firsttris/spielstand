//! The real Ludusavi engine against fixture folders: a native Linux save and a Wine prefix.

use std::collections::BTreeSet;

use ludusavi::{
    path::StrictPath,
    resource::{
        config::{Config, Root},
        manifest::{Manifest, Store},
    },
};
use spielstand_agent::{
    engine::{Ludusavi, Scanner},
    roots::LaterRoots,
};

#[test]
fn finds_native_and_wine_saves() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let native = home.join(".local/share/DemoGame");
    std::fs::create_dir_all(&native).unwrap();
    std::fs::write(native.join("save1.dat"), "native").unwrap();
    let prefix = dir.path().join("Games/wine-game");
    let roaming = prefix.join("drive_c/users/steamuser/AppData/Roaming/WineGame");
    std::fs::create_dir_all(&roaming).unwrap();
    std::fs::write(roaming.join("slot.sav"), "wine").unwrap();

    let manifest: Manifest = serde_yaml::from_str(
        r#"
Demo Game:
  files:
    <home>/.local/share/DemoGame:
      tags: [save]
  cloud:
    steam: true
Wine Game:
  files:
    <winAppData>/WineGame:
      tags: [save]
Not Installed:
  files:
    <home>/.local/share/Nothing:
      tags: [save]
"#,
    )
    .unwrap();
    let config = Config {
        roots: vec![
            Root::new(home.to_string_lossy().to_string(), Store::OtherHome),
            Root::new(prefix.to_string_lossy().to_string(), Store::OtherWine),
        ],
        ..Config::default()
    };
    let app = StrictPath::from(dir.path().join("app"));
    let engine = Ludusavi::with(config.clone(), manifest.clone(), app.clone());

    let games: BTreeSet<String> = engine.games_with_saves().into_iter().collect();
    assert_eq!(
        games,
        ["Demo Game", "Wine Game"].into_iter().map(String::from).collect()
    );
    // The service looks with fewer threads and finds the same.
    let background = Ludusavi::with(config, manifest, app).in_background().unwrap();
    let found: BTreeSet<String> = background.games_with_saves().into_iter().collect();
    assert_eq!(found, games);
    assert_eq!(
        engine.save_files("Demo Game").unwrap(),
        vec![native.join("save1.dat")]
    );
    assert_eq!(
        engine.save_files("Wine Game").unwrap(),
        vec![roaming.join("slot.sav")]
    );
    // The places are those found lately (looking again hashes every save); the files are always
    // looked for.
    std::fs::write(native.join("save2.dat"), "new").unwrap();
    assert_eq!(engine.save_places("Demo Game"), vec![native.join("save1.dat")]);
    assert_eq!(engine.save_files("Demo Game").unwrap().len(), 2);
    assert_eq!(engine.save_places("Demo Game").len(), 2);
    assert!(engine.steam_cloud("Demo Game"));
    assert!(!engine.steam_cloud("Wine Game"));
    let anchors = engine.anchors();
    assert!(anchors.roots.iter().any(|(store, _)| store == "otherWine"));
}

/// Laufzeit and game-folder prefixes are not in Ludusavi's config: they are added at run time.
/// A profile linked to `steamuser` (as Proton and Laufzeit make it) is found twice by Ludusavi's
/// `users/*`; reading the disk counts the file once, under `<user>`.
#[cfg(unix)]
#[test]
fn finds_saves_in_prefixes_added_later_and_counts_linked_profiles_once() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = dir.path().join("Games/Hades/prefix");
    let users = prefix.join("drive_c/users");
    let roaming = users.join("steamuser/AppData/Roaming/Supergiant Games/Hades");
    std::fs::create_dir_all(&roaming).unwrap();
    std::os::unix::fs::symlink("steamuser", users.join("tristan")).unwrap();
    std::fs::write(prefix.join("system.reg"), "WINE REGISTRY Version 2\n").unwrap();
    std::fs::write(roaming.join("Profile1.sav"), "hades").unwrap();

    let manifest: Manifest = serde_yaml::from_str(
        r#"
Hades:
  files:
    <winAppData>/Supergiant Games/Hades:
      tags: [save]
"#,
    )
    .unwrap();
    let engine = Ludusavi::with(
        Config::default(),
        manifest,
        StrictPath::from(dir.path().join("app")),
    );
    assert!(engine.save_files("Hades").unwrap().is_empty(), "not a root yet");

    engine.configure(
        vec![prefix.clone()],
        vec![dir.path().join("Games")],
        Default::default(),
    );
    let found = engine.save_files("Hades").unwrap();
    assert!(!found.is_empty(), "the configured prefix is scanned");
    assert_eq!(engine.games_with_saves(), vec!["Hades".to_string()]);
    assert_eq!(engine.find_title("HADES").as_deref(), Some("Hades"));
    assert!(engine.anchors().roots.iter().any(|(store, _)| store == "games"));

    let disk = spielstand_agent::disk::read(&engine, "Hades", &Default::default()).unwrap();
    assert_eq!(disk.files.len(), 1, "{:?}", disk.files);
    assert_eq!(
        disk.files[0].path,
        "<prefix>/drive_c/users/<user>/AppData/Roaming/Supergiant Games/Hades/Profile1.sav"
    );
    assert_eq!(disk.prefix.as_deref(), Some(prefix.as_path()));

    // Finding the places without reading the files gives the same files and prefix.
    let found = spielstand_agent::disk::find(&engine, "Hades", &Default::default());
    let paths = |sources: &[spielstand_core::pack::Source]| -> Vec<std::path::PathBuf> {
        sources.iter().map(|s| s.path.clone()).collect()
    };
    assert_eq!(paths(&found.sources), paths(&disk.sources));
    assert_eq!(found.prefix, disk.prefix);
}

/// Writing a version into a save folder Ludusavi scans as a whole: the agent's own staging file
/// appears in that scan for a moment and must not be taken for a stray save.
#[test]
fn a_version_is_written_into_a_folder_ludusavi_scans_as_a_whole() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = dir.path().join("Games/Hades/prefix");
    let saves = prefix.join("drive_c/users/steamuser/AppData/Roaming/Supergiant Games/Hades");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(prefix.join("system.reg"), "WINE REGISTRY Version 2\n").unwrap();
    std::fs::write(saves.join("Profile1.sav"), "old").unwrap();
    let manifest: Manifest = serde_yaml::from_str(
        "Hades:\n  files:\n    <winAppData>/Supergiant Games/Hades:\n      tags: [save]\n",
    )
    .unwrap();
    let engine = Ludusavi::with(
        Config::default(),
        manifest,
        StrictPath::from(dir.path().join("app")),
    );
    engine.configure(vec![prefix.clone()], vec![], Default::default());

    // A version holding "new", packed from a copy of the folder.
    std::fs::write(saves.join("Profile1.sav"), "new").unwrap();
    let disk = spielstand_agent::disk::read(&engine, "Hades", &Default::default()).unwrap();
    let blob = dir.path().join("v.tar.zst");
    let packed = spielstand_core::pack::pack(&disk.sources, &blob).unwrap();
    std::fs::write(saves.join("Profile1.sav"), "old").unwrap();
    std::fs::write(saves.join(".Profile1.sav.spielstand-new"), "left over").unwrap();
    let meta = spielstand_protocol::VersionMeta {
        id: "v".into(),
        game: "Hades".into(),
        parent: None,
        device: "d".into(),
        created_at: chrono::Utc::now(),
        trigger: spielstand_protocol::Trigger::Manual,
        session_seconds: None,
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: None,
        title: None,
        merged_from: None,
    };
    let dirs = spielstand_agent::config::Dirs::under(&dir.path().join("agent"));
    spielstand_agent::disk::write(&dirs, &engine, &meta, &blob, Some(&prefix)).unwrap();
    assert_eq!(
        std::fs::read_to_string(saves.join("Profile1.sav")).unwrap(),
        "new"
    );
    assert!(!dirs.trash().exists(), "nothing was taken for a stray save");
}

/// Custom games from the settings join the manifest: a game it lacks, and more places for one
/// it knows (Ludusavi's `add_custom_game`); without them it is the manifest again.
#[test]
fn custom_games_add_games_and_places_to_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let indie = home.join(".local/share/Indie/saves");
    let moved = home.join("Games/Hades-saves");
    let known = home.join(".local/share/Hades");
    for d in [&indie, &moved, &known] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(indie.join("slot1"), "indie").unwrap();
    std::fs::write(moved.join("Profile1.sav"), "moved").unwrap();
    std::fs::write(known.join("Profile2.sav"), "known").unwrap();
    let manifest: Manifest =
        serde_yaml::from_str("Hades:\n  files:\n    <home>/.local/share/Hades:\n      tags: [save]\n")
            .unwrap();
    let config = Config {
        roots: vec![Root::new(home.to_string_lossy().to_string(), Store::OtherHome)],
        ..Config::default()
    };
    let engine = Ludusavi::with(config, manifest, StrictPath::from(dir.path().join("app")));
    assert!(engine.in_manifest("Hades"));
    assert!(!engine.in_manifest("Indie"));

    engine.set_custom_games(&[
        spielstand_protocol::CustomGame {
            name: "Indie".into(),
            files: vec!["<home>/.local/share/Indie/saves".into()],
            ..Default::default()
        },
        spielstand_protocol::CustomGame {
            name: "Hades".into(),
            files: vec!["<home>/Games/Hades-saves".into()],
            extend: true,
            ..Default::default()
        },
    ]);
    assert_eq!(engine.save_files("Indie").unwrap(), vec![indie.join("slot1")]);
    assert_eq!(
        engine.save_files("Hades").unwrap(),
        vec![known.join("Profile2.sav"), moved.join("Profile1.sav")],
        "extended, not replaced"
    );
    assert!(
        !engine.in_manifest("Indie"),
        "a custom game is not the manifest's"
    );
    assert_eq!(engine.find_title("indie").as_deref(), Some("Indie"));

    engine.set_custom_games(&[]);
    assert!(engine.save_files("Indie").unwrap().is_empty());
    assert_eq!(
        engine.save_files("Hades").unwrap(),
        vec![known.join("Profile2.sav")]
    );
}

/// A game installed while the agent runs is recognised by its install folder without a restart,
/// so it counts as running (and nothing is loaded into it) the first time it is started.
#[test]
fn a_game_installed_later_has_an_install_folder() {
    let dir = tempfile::tempdir().unwrap();
    let steam = dir.path().join("steam");
    std::fs::create_dir_all(steam.join("steamapps/common/Old Game")).unwrap();
    let manifest: Manifest = serde_yaml::from_str(
        r#"
Old Game: { files: { <base>/save: {} }, installDir: { Old Game: {} } }
New Game: { files: { <base>/save: {} }, installDir: { New Game: {} } }
"#,
    )
    .unwrap();
    let config = Config {
        roots: vec![Root::new(steam.to_string_lossy().to_string(), Store::Steam)],
        ..Config::default()
    };
    let engine = Ludusavi::with(config, manifest, StrictPath::from(dir.path().join("app")));
    let games =
        |engine: &Ludusavi| -> Vec<String> { engine.install_dirs().into_iter().map(|(g, _)| g).collect() };
    assert_eq!(games(&engine), vec!["Old Game"]);
    std::fs::create_dir_all(steam.join("steamapps/common/New Game")).unwrap();
    assert_eq!(games(&engine), vec!["New Game", "Old Game"]);
}

/// Faugus keeps its games in `games.json` (Ludusavi's `src/scan/launchers/faugus.rs`): one added
/// while the agent runs is noticed, and its saves are found in the prefix named there.
#[cfg(target_os = "linux")]
#[test]
fn a_game_added_to_faugus_later_is_found_in_its_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let faugus = dir.path().join("faugus-launcher");
    std::fs::create_dir_all(&faugus).unwrap();
    std::fs::write(faugus.join("games.json"), "[]").unwrap();
    let manifest: Manifest = serde_yaml::from_str("Hades: { files: { <winAppData>/Hades: {} } }").unwrap();
    let config = Config {
        roots: vec![Root::new(faugus.to_string_lossy().to_string(), Store::Faugus)],
        ..Config::default()
    };
    let engine = Ludusavi::with(config, manifest, StrictPath::from(dir.path().join("app")));
    assert!(engine.install_dirs().is_empty());
    let prefix = dir.path().join("Faugus/hades");
    let game = prefix.join("drive_c/Games/Hades");
    let save = prefix.join("drive_c/users/steamuser/AppData/Roaming/Hades/1.sav");
    std::fs::create_dir_all(&game).unwrap();
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(&save, "level 3").unwrap();
    let entry = serde_json::json!([{
        "gameid": "hades", "title": "Hades", "path": game.join("Hades.exe"), "prefix": prefix,
    }]);
    std::fs::write(faugus.join("games.json"), entry.to_string()).unwrap();
    assert_eq!(engine.install_dirs(), vec![("Hades".to_string(), game)]);
    assert_eq!(engine.save_files("Hades").unwrap(), vec![save]);
}

/// A Steam library on a drive that is mounted while the agent runs.
#[test]
fn a_library_that_turns_up_later_is_looked_into_and_anchors_paths() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("sd/library");
    let manifest: Manifest =
        serde_yaml::from_str("Indie: { files: { <base>/Saves: {} }, installDir: { Indie: {} } }").unwrap();
    let mounted = library.clone();
    let later = LaterRoots::new(Box::new(move || {
        let root = Root::new(mounted.to_string_lossy().to_string(), Store::Steam);
        mounted.is_dir().then_some(root).into_iter().collect()
    }));
    let engine = Ludusavi::with(
        Config::default(),
        manifest,
        StrictPath::from(dir.path().join("app")),
    )
    .with_later_roots(later);
    let look = || {
        engine.configure(vec![], vec![], Default::default());
        spielstand_agent::disk::read(&engine, "Indie", &Default::default())
            .unwrap()
            .files
    };
    assert!(look().is_empty());
    let saves = library.join("steamapps/common/Indie/Saves");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("1.sav"), "level 3").unwrap();
    let found: Vec<String> = look().into_iter().map(|f| f.path).collect();
    assert_eq!(found, ["<root:steam>/steamapps/common/Indie/Saves/1.sav"]);
}

/// What is in a folder that cannot be read is not gone. (Root reads every folder.)
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_is_an_error_not_an_empty_one() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let locked = home.join("Indie/slot 2");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(home.join("Indie/1.sav"), "a").unwrap();
    std::fs::write(locked.join("2.sav"), "b").unwrap();
    std::os::unix::fs::symlink("nowhere", home.join("Indie/link to nothing")).unwrap();
    let manifest: Manifest = serde_yaml::from_str("Indie: { files: { <home>/Indie: {} } }").unwrap();
    let config = Config {
        roots: vec![Root::new(home.to_string_lossy().to_string(), Store::OtherHome)],
        ..Config::default()
    };
    let engine = Ludusavi::with(config, manifest, StrictPath::from(dir.path().join("app")));
    assert_eq!(engine.save_files("Indie").unwrap().len(), 2);
    let mode = |mode| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    if std::fs::read_dir(&locked).is_err() {
        let error = engine.save_files("Indie").unwrap_err();
        assert!(error.to_string().contains("slot 2"), "{error}");
        assert_eq!(engine.games_with_saves(), ["Indie"], "it still has saves");
    }
    mode(0o755);
}

/// The same for a folder on the way to a save the manifest names with a wildcard: a folder per
/// account, which Ludusavi's glob leaves out when it cannot list what it is in.
#[cfg(unix)]
#[test]
fn a_folder_on_the_way_to_a_save_that_cannot_be_read_is_an_error_too() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let accounts = home.join("Indie/accounts");
    std::fs::create_dir_all(accounts.join("7")).unwrap();
    std::fs::write(home.join("Indie/options"), "a").unwrap();
    std::fs::write(accounts.join("7/1.sav"), "b").unwrap();
    let manifest: Manifest = serde_yaml::from_str(
        "Indie: { files: { <home>/Indie/options: {}, <home>/Indie/accounts/<storeUserId>/1.sav: {} } }",
    )
    .unwrap();
    let config = Config {
        roots: vec![Root::new(home.to_string_lossy().to_string(), Store::OtherHome)],
        ..Config::default()
    };
    let engine = Ludusavi::with(config, manifest, StrictPath::from(dir.path().join("app")));
    assert_eq!(engine.save_files("Indie").unwrap().len(), 2);
    let mode = |mode| std::fs::set_permissions(&accounts, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let is_locked = std::fs::read_dir(&accounts).is_err();
    let found = engine.save_files("Indie");
    mode(0o755);
    if is_locked {
        let error = found.unwrap_err();
        assert!(error.to_string().contains("accounts"), "{error}");
    }
}

/// A drive's own `lost+found` can only be read by root and never holds saves.
#[cfg(unix)]
#[test]
fn the_lost_and_found_of_a_drive_is_no_folder_of_saves() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let drive = dir.path().join("drive");
    std::fs::create_dir_all(drive.join("7")).unwrap();
    std::fs::write(drive.join("7/1.sav"), "a").unwrap();
    let locked = drive.join("lost+found");
    std::fs::create_dir(&locked).unwrap();
    let manifest: Manifest =
        serde_yaml::from_str("Indie: { files: { <home>/*/*/1.sav: {}, <home>/*/1.sav: {} } }").unwrap();
    let config = Config {
        roots: vec![Root::new(drive.to_string_lossy().to_string(), Store::OtherHome)],
        ..Config::default()
    };
    let engine = Ludusavi::with(config, manifest, StrictPath::from(dir.path().join("app")));
    let mode = |mode| std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    let found = engine.save_files("Indie");
    mode(0o755);
    assert_eq!(found.unwrap(), [drive.join("7/1.sav")]);
}

/// Ludusavi's paths are text, and its glob leaves such a name out: the file is never missing without
/// a word, wherever the manifest names it.
#[cfg(target_os = "linux")]
#[test]
fn a_save_whose_name_is_not_unicode_is_an_error_that_names_it() {
    use std::os::unix::ffi::OsStrExt;
    let odd = |name: &[u8]| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(name));
    for (files, saves) in [
        ("<home>/Indie", "Indie/slots"),
        ("<home>/Indie/*.sav", "Indie"),
        ("<home>/*/accounts/<storeUserId>/a.sav", "Indie/accounts"),
        ("<home>/Indie/<storeUserId>/a.*", "Indie"),
        ("<home>/Indie/**/a.sav", "Indie"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(home.join(saves)).unwrap();
        let config = Config {
            roots: vec![Root::new(home.to_string_lossy().to_string(), Store::OtherHome)],
            ..Config::default()
        };
        let manifest: Manifest =
            serde_yaml::from_str(&format!("Indie: {{ files: {{ {files}: {{}} }} }}")).unwrap();
        let engine = Ludusavi::with(config, manifest, StrictPath::from(dir.path().join("app")));
        let of_no_interest = home.join(saves).join(odd(b"p\xe4th.bak"));
        if !files.ends_with("Indie") {
            std::fs::write(&of_no_interest, "x").unwrap();
        }
        assert!(engine.save_files("Indie").unwrap().is_empty(), "{files}");
        assert!(engine.games_with_saves().is_empty(), "{files}");

        let save = match files.contains("/a.") {
            true => home.join(saves).join(odd(b"M\xfcller")).join("a.sav"),
            false => home.join(saves).join(odd(b"M\xfcller.sav")),
        };
        std::fs::create_dir_all(save.parent().unwrap()).unwrap();
        std::fs::write(&save, "x").unwrap();
        let error = engine.save_files("Indie").unwrap_err();
        assert!(error.to_string().contains("M\u{fffd}ller"), "{files}: {error}");
        assert_eq!(engine.games_with_saves(), ["Indie"], "{files}");
    }
}

/// While a game runs, looking through the whole manifest waits, also at the start.
#[test]
fn the_full_scan_waits_while_a_game_runs() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(home.join("A")).unwrap();
    std::fs::write(home.join("A/save"), "1").unwrap();
    let manifest: Manifest =
        serde_yaml::from_str("A: { files: { <home>/A: {} } }\nB: { files: { <home>/B: {} } }").unwrap();
    let config = Config {
        roots: vec![Root::new(home.to_string_lossy().to_string(), Store::OtherHome)],
        ..Config::default()
    };
    let engine = std::sync::Arc::new(Ludusavi::with(
        config,
        manifest,
        StrictPath::from(dir.path().join("app")),
    ));
    engine.pause(true);
    let scanning = {
        let engine = engine.clone();
        std::thread::spawn(move || engine.games_with_saves())
    };
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!scanning.is_finished(), "the scan waits while a game runs");
    engine.pause(false);
    assert_eq!(scanning.join().unwrap(), vec!["A"]);
}

/// The service asks for the install folders (to see running games) while the whole manifest is
/// looked through, both needing the launcher scan: neither may wait for the other for good.
#[test]
fn install_folders_and_the_full_scan_do_not_wait_for_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let steam = dir.path().join("steam");
    std::fs::create_dir_all(steam.join("steamapps/common/Old Game/save")).unwrap();
    std::fs::write(steam.join("steamapps/common/Old Game/save/1"), "1").unwrap();
    let manifest: Manifest =
        serde_yaml::from_str("Old Game: { files: { <base>/save: {} }, installDir: { Old Game: {} } }")
            .unwrap();
    let config = Config {
        roots: vec![Root::new(steam.to_string_lossy().to_string(), Store::Steam)],
        ..Config::default()
    };
    for _ in 0..20 {
        let engine = std::sync::Arc::new(
            Ludusavi::with(
                config.clone(),
                manifest.clone(),
                StrictPath::from(dir.path().join("app")),
            )
            .in_background()
            .unwrap(),
        );
        let (done, finished) = std::sync::mpsc::channel();
        for scan in [true, false] {
            let (engine, done) = (engine.clone(), done.clone());
            std::thread::spawn(move || {
                let found = if scan {
                    engine.games_with_saves().len()
                } else {
                    engine.install_dirs().len()
                };
                done.send(found).unwrap();
            });
        }
        for _ in 0..2 {
            let found = finished
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("both finish");
            assert_eq!(found, 1);
        }
    }
}

/// A game that runs while the whole manifest is looked through makes its save folders then: once
/// the scan goes on, it looks at the disk as it is, not as it was before it waited, as Ludusavi's
/// own lookup would.
#[test]
fn saves_made_while_the_full_scan_waits_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let prefix = dir.path().join("Games/wine");
    let roaming = prefix.join("drive_c/users/steamuser/AppData/Roaming");
    std::fs::create_dir_all(&roaming).unwrap();
    let manifest: Manifest = serde_yaml::from_str(
        r#"
A: { files: { <home>/Dev/A: {}, <winAppData>/Dev/A: {} } }
B: { files: { <home>/Dev/B: {} } }
C: { files: { <winAppData>/Dev/C: {} } }
"#,
    )
    .unwrap();
    let config = Config {
        roots: vec![
            Root::new(home.to_string_lossy().to_string(), Store::OtherHome),
            Root::new(prefix.to_string_lossy().to_string(), Store::OtherWine),
        ],
        ..Config::default()
    };
    let engine = std::sync::Arc::new(Ludusavi::with(
        config,
        manifest,
        StrictPath::from(dir.path().join("app")),
    ));
    engine.pause(true);
    let scanning = {
        let engine = engine.clone();
        std::thread::spawn(move || engine.games_with_saves())
    };
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!scanning.is_finished(), "the scan waits while a game runs");
    for save in [home.join("Dev/B"), roaming.join("Dev/C")] {
        std::fs::create_dir_all(&save).unwrap();
        std::fs::write(save.join("save"), "1").unwrap();
    }
    engine.pause(false);
    assert_eq!(scanning.join().unwrap(), vec!["B", "C"]);
}
