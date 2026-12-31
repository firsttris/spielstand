//! The real engine: a game added to Steam as a non-Steam game, never started.
//!
//! For Linux only.

#![cfg(unix)]
mod common;

use std::{path::Path, sync::Arc};

use common::{make_prefix, pc_with_scanner, server};
use ludusavi::{
    path::StrictPath,
    resource::{
        config::{Config, Root},
        manifest::{Manifest, Store},
    },
};
use spielstand_agent::{
    Agent, Mode,
    engine::{Ludusavi, Scanner},
    settings::Sources,
};
use spielstand_protocol::{CustomGame, GameProblem};

const GAME: &str = "Hades";
const ID: u32 = 0x8a8b_8c8d;

/// As in `lookup_index.rs`.
fn shortcut(name: &str, start_dir: &str) -> Vec<u8> {
    let mut out = b"\0shortcuts\0\0\0\x02appid\0".to_vec();
    out.extend(ID.to_le_bytes());
    for (field, value) in [
        ("AppName", name),
        ("Exe", "\"/x/Hades.exe\""),
        ("StartDir", start_dir),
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

fn assert_runs_from_but_not_installed(agent: &Agent, folder: &Path) {
    assert!(agent.install_dirs().contains(&(GAME.into(), folder.into())));
    assert!(!agent.scanner.installed_games().contains(GAME));
}

#[tokio::test]
async fn a_non_steam_game_in_steam_is_not_absent() {
    let tmp = tempfile::tempdir().unwrap();
    // SAFETY: the only test in this binary, before anything reads it.
    unsafe {
        std::env::set_var("HOME", tmp.path());
        for var in ["XDG_DATA_HOME", "XDG_CONFIG_HOME", "SNAP_USER_DATA"] {
            std::env::remove_var(var);
        }
    }
    let steam = tmp.path().join(".steam/steam");
    std::fs::create_dir_all(steam.join("steamapps/common")).unwrap();
    std::fs::create_dir_all(tmp.path().join("Hades")).unwrap();
    std::fs::create_dir_all(steam.join("userdata/1/config")).unwrap();
    let start_dir = format!("\"{}\"", tmp.path().join("Hades").display());
    std::fs::write(
        steam.join("userdata/1/config/shortcuts.vdf"),
        shortcut(GAME, &start_dir),
    )
    .unwrap();

    let manifest: Manifest =
        serde_yaml::from_str("Hades:\n  files:\n    <winAppData>/Hades:\n      tags: [save]\n").unwrap();
    let engine = |root: Root, app: &str| -> Arc<dyn Scanner> {
        let config = Config {
            roots: vec![root],
            ..Config::default()
        };
        Arc::new(Ludusavi::with(
            config,
            manifest.clone(),
            StrictPath::from(tmp.path().join(app)),
        ))
    };
    let s = server().await;
    let prefix = tmp.path().join("desktop/pfx");
    make_prefix(&prefix, &["steamuser"]);
    let save = prefix.join("drive_c/users/steamuser/AppData/Roaming/Hades/1.sav");
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    std::fs::write(&save, "run 1").unwrap();
    let wine = Root::new(prefix.to_string_lossy().to_string(), Store::OtherWine);
    let desktop = pc_with_scanner(&s, "desktop", |_| (engine(wine, "a"), Sources::default())).await;
    desktop.agent.after_session(GAME, 60).await.unwrap();
    std::fs::remove_dir_all(tmp.path().join("desktop")).unwrap();

    let root = Root::new(steam.to_string_lossy().to_string(), Store::Steam);
    let deck = pc_with_scanner(&s, "deck", |_| (engine(root, "b"), Sources::default())).await;
    // Steam's record is read: `<winAppData>` would be found below the shortcut's compatdata.
    let probe = steam.join(format!(
        "steamapps/compatdata/{ID}/pfx/drive_c/users/steamuser/AppData/Roaming/Hades/1.sav"
    ));
    std::fs::create_dir_all(probe.parent().unwrap()).unwrap();
    std::fs::write(&probe, "x").unwrap();
    assert_eq!(
        deck.agent.scanner.save_files(GAME).unwrap().len(),
        1,
        "the shortcut is known"
    );
    std::fs::remove_dir_all(steam.join("steamapps/compatdata")).unwrap();

    assert!(deck.agent.sync_game(GAME, Mode::Background).await.is_err());
    let report = deck.agent.report().await.unwrap();
    let hades = report.games.iter().find(|g| g.game == GAME).unwrap();
    assert_eq!(hades.problem, Some(GameProblem::NoPrefix));
    assert!(!hades.absent, "Steam has it in its library as a non-Steam game");

    // Its folder tells that it runs, not that it is installed: the shortcut may have outlived it.
    assert_runs_from_but_not_installed(&deck.agent, &tmp.path().join("Hades"));

    // A game added to Steam while the agent runs, which only the settings know.
    let engine = &deck.agent.scanner;
    let indie = CustomGame {
        name: "Indie".into(),
        files: vec!["<winAppData>/Indie".into()],
        ..Default::default()
    };
    engine.set_custom_games(std::slice::from_ref(&indie));
    assert!(!engine.is_shortcut("Indie"));
    let vdf = steam.join("userdata/1/config/shortcuts.vdf");
    let written = std::fs::metadata(&vdf).unwrap().modified().unwrap();
    std::fs::write(&vdf, shortcut("Indie", &start_dir)).unwrap();
    let vdf = std::fs::File::options().write(true).open(&vdf).unwrap();
    vdf.set_modified(written + std::time::Duration::from_secs(2))
        .unwrap();
    engine.install_dirs();
    assert!(engine.is_shortcut("Indie"), "read again when Steam wrote them");
    assert!(!engine.is_shortcut(GAME));
    engine.set_custom_games(&[]);
    assert!(!engine.is_shortcut("Indie"));
    engine.set_custom_games(&[indie]);
    assert!(engine.is_shortcut("Indie"), "read again for the games known now");
}
