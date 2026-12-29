//! The command line an assistant drives, as the real binary against a real server: look at the
//! games, try a custom game out, propose it, choose a prefix, back a game up only.
//! For Linux only (Windows: `windows.rs`).

#![cfg(unix)]

mod common;

use std::path::Path;

use common::cli::{Cli, game};
use serde_json::Value;
use spielstand_agent::config::{AgentConfig, Dirs};

async fn rows(server: &common::Server) -> Vec<Value> {
    server
        .admin(reqwest::Method::GET, "/api/custom-games")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_assistant_tries_a_custom_game_out_and_proposes_it_for_this_pc() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    cli.save(".local/share/Hades/Profile1.sav", "hades");
    cli.save(".local/share/Indie/saves/slot1", "indie");
    cli.save(".local/share/Indie/shader-cache/big.bin", "not a save");
    let indie = [
        "custom",
        "add",
        "--name",
        "Indie Game",
        "--path",
        "<xdgData>/Indie/saves",
    ];

    let tried = cli.run(&[&indie[..], &["--dry-run", "--json"]].concat()).await;
    assert!(tried.ok, "{}", tried.stderr);
    let files = tried.json()["files"].as_array().unwrap().clone();
    assert_eq!(files.len(), 1, "only the save folder: {files:?}");
    assert_eq!(files[0]["portable"], "<home>/.local/share/Indie/saves/slot1");
    assert!(rows(&server).await.is_empty(), "a dry run changes nothing");

    let broad = cli
        .run(&["custom", "add", "--name", "Indie Game", "--path", "<home>/*"])
        .await;
    assert!(!broad.ok);
    assert!(broad.stderr.contains("Ordner mit Namen"), "{}", broad.stderr);
    let known = cli
        .run(&["custom", "add", "--name", "Hades", "--path", "<home>/Hades"])
        .await;
    assert!(!known.ok);
    assert!(known.stderr.contains("--extend"), "{}", known.stderr);
    let unknown_extend = cli
        .run(&[
            "custom",
            "add",
            "--extend",
            "--name",
            "Indie Game",
            "--path",
            "<xdgData>/Indie/saves",
        ])
        .await;
    assert!(!unknown_extend.ok);
    assert!(
        unknown_extend.stderr.contains("--extend"),
        "{}",
        unknown_extend.stderr
    );
    cli.save(".local/share/HadesExtra/slot1.sav", "hades extra");
    let extend_dry = cli
        .run(&[
            "custom",
            "add",
            "--extend",
            "--name",
            "Hades",
            "--path",
            "<xdgData>/HadesExtra",
            "--dry-run",
            "--json",
        ])
        .await;
    assert!(extend_dry.ok, "{}", extend_dry.stderr);
    assert_eq!(extend_dry.json()["game"]["extend"], true);
    let extend_proposed = cli
        .run(&[
            "custom",
            "add",
            "--extend",
            "--name",
            "Hades",
            "--path",
            "<xdgData>/HadesExtra",
        ])
        .await;
    assert!(extend_proposed.ok, "{}", extend_proposed.stderr);
    let removed_hades = cli.run(&["custom", "remove", "Hades"]).await;
    assert!(removed_hades.ok, "{}", removed_hades.stderr);
    let nothing = cli
        .run(&["custom", "add", "--name", "Other", "--path", "<home>/Other"])
        .await;
    assert!(!nothing.ok);
    assert!(nothing.stderr.contains("keine Datei"), "{}", nothing.stderr);

    let proposed = cli.run(&indie).await;
    assert!(proposed.ok, "{}", proposed.stderr);
    assert!(proposed.stdout.contains("Web-UI"), "{}", proposed.stdout);
    let listed = rows(&server).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["proposedByName"], "desktop");

    let games = cli.run(&["games", "--json"]).await;
    assert!(games.ok, "{}", games.stderr);
    let games = games.json();
    assert_eq!(games["online"], true);
    let hades = game(&games, "Hades");
    assert_eq!(hades["source"], "ludusavi");
    assert_eq!(hades["tracked"], false);
    let custom = game(&games, "Indie Game");
    assert_eq!(custom["source"], "custom");
    assert_eq!(custom["proposed"], true);
    assert_eq!(custom["configuredMode"], "sync");
    assert_eq!(
        custom["effectiveMode"], "backup",
        "only backed up until taken over"
    );

    server.take_over("Indie Game").await;
    let explained = cli.run(&["explain", "Indie Game", "--json"]).await;
    assert!(explained.ok, "{}", explained.stderr);
    let explained = explained.json();
    assert_eq!(explained["proposed"], false);
    assert_eq!(explained["effectiveMode"], "sync");
    assert_eq!(explained["files"].as_array().unwrap().len(), 1);
    let words = cli.run(&["explain", "Indie Game"]).await;
    assert!(
        words
            .stdout
            .contains("gespeichert als <home>/.local/share/Indie/saves/slot1"),
        "{}",
        words.stdout
    );

    let removed = cli.run(&["custom", "remove", "Indie Game"]).await;
    assert!(!removed.ok, "taken over: only the web UI removes it");
    assert!(removed.stderr.contains("Web-UI"), "{}", removed.stderr);

    let unknown = cli.run(&["explain", "hades"]).await;
    assert!(
        unknown.stderr.contains("„Hades“"),
        "a hint at the manifest's name: {}",
        unknown.stderr
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prefix_is_chosen_a_game_backed_up_only_and_the_skill_installed() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let not_a_prefix = cli.home.join("Games/Hades");
    std::fs::create_dir_all(&not_a_prefix).unwrap();
    let path = |p: &Path| p.to_string_lossy().to_string();

    let refused = cli.run(&["choose", "Hades", &path(&not_a_prefix)]).await;
    assert!(!refused.ok);
    assert!(refused.stderr.contains("kein Wine-Prefix"), "{}", refused.stderr);
    let prefix = cli.home.join("Games/Hades/pfx");
    common::make_prefix(&prefix, &["steamuser"]);
    let chosen = cli.run(&["choose", "Hades", "~/Games/Hades/pfx"]).await;
    assert!(chosen.ok, "{}", chosen.stderr);
    let (stored,): (String,) = sqlx::query_as("SELECT prefix FROM prefix_choices WHERE game = 'Hades'")
        .fetch_one(&server.state.db)
        .await
        .unwrap();
    assert_eq!(Path::new(&stored), prefix);

    let backed_up = cli.run(&["backup-only", "Hades"]).await;
    assert!(backed_up.ok, "{}", backed_up.stderr);
    let (mode,): (String,) = sqlx::query_as("SELECT mode FROM game_modes WHERE game = 'Hades'")
        .fetch_one(&server.state.db)
        .await
        .unwrap();
    assert_eq!(mode, "backup");

    let skills = cli.root.join("skills");
    let installed = cli.run(&["skill", "install", "--dir", &path(&skills)]).await;
    assert!(installed.ok, "{}", installed.stderr);
    let text = std::fs::read_to_string(skills.join("spielstand/SKILL.md")).unwrap();
    assert!(text.starts_with("---\nname: spielstand\n"));
    for command in ["games --json", "custom add", "--dry-run", "choose", "backup-only"] {
        assert!(text.contains(command), "the skill names `{command}`");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_server_nothing_is_proposed_and_it_says_so() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    cli.save(".local/share/Indie/saves/slot1", "indie");
    let dirs = Dirs::under(&cli.root.join("agent"));
    let mut config = AgentConfig::load(&dirs).unwrap();
    config.server = "http://127.0.0.1:9".into();
    config.save(&dirs).unwrap();

    let tried = cli
        .run(&[
            "custom",
            "add",
            "--name",
            "Indie",
            "--path",
            "<xdgData>/Indie/saves",
            "--dry-run",
        ])
        .await;
    assert!(tried.ok, "a dry run needs no server: {}", tried.stderr);
    let proposed = cli
        .run(&[
            "custom",
            "add",
            "--name",
            "Indie",
            "--path",
            "<xdgData>/Indie/saves",
        ])
        .await;
    assert!(!proposed.ok);
    assert!(
        proposed.stderr.contains("nicht erreichbar"),
        "{}",
        proposed.stderr
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_again_keeps_this_pc_one_device_with_its_settings() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let dirs = Dirs::under(&cli.root.join("agent"));
    let before = AgentConfig::load(&dirs).unwrap();
    // The same server under another address (as behind a proxy) is still the same server.
    AgentConfig {
        restore_steam_cloud_games: true,
        server: "http://127.0.0.1:1".into(),
        ..before.clone()
    }
    .save(&dirs)
    .unwrap();
    let code: Value = server
        .admin(reqwest::Method::POST, "/api/pair-codes")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let ran = cli
        .run(&[
            "pair",
            "--server",
            &server.url,
            "--code",
            code["code"].as_str().unwrap(),
        ])
        .await;
    assert!(ran.ok, "{}", ran.stderr);

    let after = AgentConfig::load(&dirs).unwrap();
    assert_eq!(after.device_id, before.device_id);
    assert_ne!(after.token, before.token);
    assert_eq!(after.name, "desktop");
    assert!(after.restore_steam_cloud_games);
    let devices: Vec<Value> = server
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(devices.len(), 1, "{devices:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_english_session_gets_english_answers() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    let out = cli
        .command(&["explain", "Nothing Known"])
        .env_remove("SPIELSTAND_LANG")
        .env("LANG", "en_US.UTF-8")
        .output()
        .await
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("Neither this PC nor the server knows “Nothing Known”."),
        "{said}"
    );
}

/// `explain` says what is wrong with the saves instead of that there are none.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn explain_names_a_save_that_cannot_be_read() {
    use std::os::unix::ffi::OsStrExt;
    let s = common::server().await;
    let cli = Cli::paired(&s).await;
    cli.save(".local/share/Hades/1.sav", "level 1");
    let odd = std::ffi::OsStr::from_bytes(b"M\xfcller.sav");
    std::fs::write(cli.home.join(".local/share/Hades").join(odd), "level 2").unwrap();
    let words = cli.run(&["explain", "Hades"]).await;
    assert!(words.ok, "{}", words.stderr);
    assert!(words.stdout.contains("M\u{fffd}ller.sav"), "{}", words.stdout);
    assert!(
        !words.stdout.contains("Keine Spielstand-Dateien"),
        "{}",
        words.stdout
    );
    let explained = cli.run(&["explain", "Hades", "--json"]).await.json();
    assert_eq!(explained["problem"]["kind"], "backupFailed");
}

/// The manifest calls the game "Hades (2020)" now; it goes by the name it has versions under.
#[tokio::test]
async fn a_renamed_game_is_found_by_either_name() {
    let s = common::server().await;
    let cli = Cli::paired(&s).await;
    cli.save(".local/share/Hades/1.sav", "level 1");
    let synced = cli.run(&["sync", "Hades"]).await;
    assert!(synced.ok, "{}", synced.stderr);
    let renamed =
        common::cli::MANIFEST.replacen("Hades:", "Hades (2020):", 1) + "Hades:\n  alias: Hades (2020)\n";
    std::fs::write(cli.root.join("manifest.yaml"), renamed).unwrap();
    for name in ["Hades", "Hades (2020)"] {
        let explained = cli.run(&["explain", name, "--json"]).await.json();
        assert_eq!(explained["game"], "Hades", "{name}");
        assert_eq!(explained["tracked"], true, "{name}");
        assert_eq!(
            explained["files"].as_array().unwrap().len(),
            1,
            "{name} {explained}"
        );
    }
}
