//! The agent on Windows, as the real binary with Ludusavi's own scan: a save made in a Proton
//! prefix is loaded where the Windows game reads it, and what is played there goes back.
//!
//! Windows does not let a program choose another home folder, so this writes into the account's
//! real `%APPDATA%`, into a folder of its own that it removes again.

#![cfg(windows)]

mod common;

use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use common::cli::Cli;
use spielstand_agent::{Mode, engine::FakeScanner, running, settings::Sources, update};
use spielstand_core::portable::Anchors;

/// The game's folder in `%APPDATA%`.
struct Saves(PathBuf);

impl Saves {
    fn new() -> Self {
        let appdata = PathBuf::from(std::env::var_os("APPDATA").unwrap());
        Self(appdata.join(format!("Spielstand test {}", uuid::Uuid::new_v4())))
    }
    fn name(&self) -> String {
        self.0.file_name().unwrap().to_string_lossy().into()
    }
    fn read(&self) -> Option<String> {
        std::fs::read_to_string(self.0.join("slot 1.sav")).ok()
    }
}

impl Drop for Saves {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The binary with what a Windows program needs of its environment.
fn command(cli: &Cli, args: &[&str]) -> tokio::process::Command {
    let mut command = cli.command(args);
    for name in [
        "APPDATA",
        "LOCALAPPDATA",
        "USERPROFILE",
        "SystemRoot",
        "SystemDrive",
        "ComSpec",
    ] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

async fn run(cli: &Cli, args: &[&str]) -> String {
    let out = command(cli, args).output().await.unwrap();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).to_string();
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        text(&out.stdout),
        text(&out.stderr)
    );
    text(&out.stdout)
}

/// A Steam Deck with the game in a Proton prefix.
async fn deck(server: &common::Server, folder: &str) -> (common::Pc, PathBuf) {
    let in_prefix = format!("pfx/drive_c/users/steamuser/AppData/Roaming/{folder}");
    let pc = common::pc_with(server, "deck", |home| {
        common::make_prefix(&home.join("pfx"), &["steamuser"]);
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: BTreeMap::from([("Hades".to_string(), vec![home.join(&in_prefix)])]),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    let save = pc.home.join(&in_prefix).join("slot 1.sav");
    std::fs::create_dir_all(save.parent().unwrap()).unwrap();
    (pc, save)
}

async fn until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..400 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for: {what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_goes_from_a_proton_prefix_to_windows_and_back() {
    let server = common::server().await;
    let saves = Saves::new();
    let cli = Cli::paired(&server).await;
    let manifest = format!(
        "Hades:\n  files:\n    <winAppData>/{}:\n      tags: [save]\n",
        saves.name()
    );
    std::fs::write(cli.root.join("manifest.yaml"), manifest).unwrap();
    let (deck, on_deck) = deck(&server, &saves.name()).await;
    std::fs::write(&on_deck, "deck").unwrap();
    deck.agent.after_session("Hades", 60).await.unwrap();

    // The wrapper loads the state before the game starts, and backs up what the game left.
    let save = saves.0.join("slot 1.sav");
    let at = |name: &str| cli.root.join(name).display().to_string();
    std::fs::write(at("played"), "windows").unwrap();
    let copy = |from: &str, to: &str| format!("@copy /y \"{from}\" \"{to}\"\r\n");
    let slot = save.display().to_string();
    let game = copy(&slot, &at("seen")) + &copy(&at("played"), &slot) + "@exit 7\r\n";
    let script = cli.root.join("game.cmd");
    std::fs::write(&script, game).unwrap();
    let script = script.display().to_string();
    let ended = command(&cli, &["launch", "--game", "Hades", "--", "cmd", "/c", &script])
        .status()
        .await
        .unwrap();
    assert_eq!(ended.code(), Some(7), "the game's own exit code");
    let seen = std::fs::read_to_string(cli.root.join("seen")).unwrap();
    assert_eq!(seen, "deck");
    assert!(running::wrapped(&cli.dirs()).is_empty());

    deck.agent.sync_game("Hades", Mode::Background).await.unwrap();
    assert_eq!(std::fs::read_to_string(&on_deck).unwrap(), "windows");
    std::fs::write(&on_deck, "deck again").unwrap();
    deck.agent.after_session("Hades", 60).await.unwrap();
    run(&cli, &["sync", "Hades"]).await;
    assert_eq!(saves.read().as_deref(), Some("deck again"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_game_counts_as_running_only_while_its_wrapper_lives() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let wait = ["launch", "--game", "Hades", "--", "ping", "-n", "4", "127.0.0.1"];
    let mut wrapper = command(&cli, &wait).spawn().unwrap();
    until("the game runs", || running::wrapped(&cli.dirs()) == ["Hades"]).await;
    wrapper.kill().await.unwrap();
    until("it ended", || running::wrapped(&cli.dirs()).is_empty()).await;
}

/// Windows does not let a running program be replaced, only renamed.
#[tokio::test(flavor = "multi_thread")]
async fn a_running_agent_is_updated() {
    let dir = tempfile::tempdir().unwrap();
    let exe = dir.path().join("spielstand-agent.exe");
    let this = env!("CARGO_BIN_EXE_spielstand-agent");
    std::fs::copy(this, &exe).unwrap();
    let mut old = tokio::process::Command::new(&exe)
        .env("SPIELSTAND_AGENT_HOME", dir.path())
        .args(["launch", "--game", "Hades", "--", "ping", "-n", "30", "127.0.0.1"])
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let new = std::fs::read(this).unwrap();
    // Twice: the program the first update moved aside still runs.
    assert_eq!(
        update::replace(&exe, &new).await.unwrap(),
        env!("CARGO_PKG_VERSION")
    );
    assert!(update::replace(&exe, b"not a program").await.is_err());
    assert_eq!(std::fs::read(&exe).unwrap(), new);
    assert_eq!(
        update::replace(&exe, &new).await.unwrap(),
        env!("CARGO_PKG_VERSION")
    );
    old.kill().await.unwrap();
}
