//! The manifest renames a game (its old name stays as an alias of the new one) or drops it, with the
//! real engine: its versions go on under the name they have, on every PC, or it is said.

mod common;

use std::{collections::BTreeSet, path::Path, sync::Arc};

use common::{Pc, Server, pc_with_scanner, server, server_contents};
use ludusavi::{
    path::StrictPath,
    resource::{
        config::{Config, Root},
        manifest::{Manifest, Store},
    },
};
use spielstand_agent::{
    Mode, Outcome,
    engine::{Ludusavi, Scanner},
    settings::Sources,
};
use spielstand_protocol::{CustomGame, GameProblem};

const BEFORE: &str = "Old: { files: { <base>/saves: {} }, steam: { id: 7 }, installDir: { TheGame: {} } }";
const AFTER: &str = "New: { files: { <base>/saves: {} }, steam: { id: 7 }, installDir: { TheGame: {} } }\n\
                     Old: { alias: New }";
const GONE: &str = "Other: { files: { <home>/other: {} } }";

fn manifest(text: &str) -> Manifest {
    serde_yaml::from_str(text).unwrap()
}

/// A PC with Steam, where the game is installed.
async fn pc(s: &Server, name: &str, text: &str) -> (Pc, Arc<Ludusavi>) {
    let mut engine = None;
    let pc = pc_with_scanner(s, name, |home| {
        let steam = home.join("steam");
        std::fs::create_dir_all(steam.join("steamapps/common/TheGame")).unwrap();
        let root = |path: &Path, store| Root::new(path.to_string_lossy().to_string(), store);
        let config = Config {
            roots: vec![root(home, Store::OtherHome), root(&steam, Store::Steam)],
            ..Config::default()
        };
        let app = StrictPath::from(home.join("app"));
        let made = Arc::new(Ludusavi::with(config, manifest(text), app));
        engine = Some(made.clone());
        (made, Sources::default())
    })
    .await;
    (pc, engine.unwrap())
}

fn play(pc: &Pc, state: &str) {
    std::fs::create_dir_all(pc.home.join("steam/steamapps/common/TheGame/saves")).unwrap();
    std::fs::write(pc.home.join("steam/steamapps/common/TheGame/saves/1.sav"), state).unwrap();
}

fn save(pc: &Pc) -> Option<String> {
    std::fs::read_to_string(pc.home.join("steam/steamapps/common/TheGame/saves/1.sav")).ok()
}

async fn sync(pc: &Pc, game: &str) -> anyhow::Result<Outcome> {
    pc.agent.sync_game(game, Mode::Background).await
}

async fn on_server(s: &Server) -> BTreeSet<String> {
    let games: Vec<(String,)> = sqlx::query_as("SELECT DISTINCT game FROM versions")
        .fetch_all(&s.state.db)
        .await
        .unwrap();
    games.into_iter().map(|(game,)| game).collect()
}

#[tokio::test]
async fn a_renamed_game_goes_on_under_the_name_it_has_versions_under() {
    let s = server().await;
    let (desktop, engine) = pc(&s, "desktop", BEFORE).await;
    play(&desktop, "level 1");
    sync(&desktop, "Old").await.unwrap();

    engine.use_manifest(manifest(AFTER));
    assert_eq!(desktop.agent.games_to_follow().await, ["Old"]);
    assert_eq!(engine.games_with_saves(), ["Old"], "no second game is found");
    assert_eq!(engine.game_for_steam_app(7).as_deref(), Some("Old"));
    assert_eq!(engine.find_title("new").as_deref(), Some("Old"));
    let installed: Vec<String> = engine.install_dirs().into_iter().map(|(game, _)| game).collect();
    assert_eq!(installed, ["Old"]);
    play(&desktop, "level 2");
    assert_eq!(sync(&desktop, "Old").await.unwrap(), Outcome::Uploaded);
    // A launch option may name it the new way.
    play(&desktop, "level 3");
    desktop.agent.after_session("New", 60).await.unwrap();
    assert_eq!(on_server(&s).await, BTreeSet::from(["Old".to_string()]));
    assert_eq!(server_contents(&s, "Old").await.len(), 3);

    // A PC that never knew it by that name.
    let (deck, _) = pc(&s, "deck", AFTER).await;
    assert_eq!(deck.agent.games_to_follow().await, ["Old"]);
    assert!(matches!(sync(&deck, "Old").await.unwrap(), Outcome::Loaded(_)));
    assert_eq!(save(&deck).as_deref(), Some("level 3"));
    // It knows the name from the start the next time, also without the server.
    let (restarted, engine) = pc(&s, "deck", AFTER).await;
    restarted.offline().learn_names(None).await;
    assert_eq!(engine.games_with_saves(), ["Old"]);
}

#[tokio::test]
async fn a_game_nobody_has_yet_goes_by_its_new_name() {
    let s = server().await;
    let (desktop, engine) = pc(&s, "desktop", AFTER).await;
    play(&desktop, "level 1");
    desktop.agent.games_to_follow().await;
    assert_eq!(engine.games_with_saves(), ["New"]);
}

/// An agent before this began a second game under the new name.
#[tokio::test]
async fn where_both_names_have_versions_every_pc_goes_on_with_the_new_one() {
    let s = server().await;
    let (desktop, engine) = pc(&s, "desktop", BEFORE).await;
    play(&desktop, "level 1");
    sync(&desktop, "Old").await.unwrap();
    let old = s.game("Old").await["head"].as_str().unwrap().to_string();
    let second = "New: { files: { <base>/saves: {} }, installDir: { TheGame: {} } }";
    let (deck, _) = pc(&s, "deck", second).await;
    play(&deck, "level 2");
    sync(&deck, "New").await.unwrap();

    engine.use_manifest(manifest(AFTER));
    assert_eq!(desktop.agent.games_to_follow().await, ["New"]);
    play(&desktop, "level 3");
    let outcome = sync(&desktop, "Old").await.unwrap();
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    assert_eq!(server_contents(&s, "Old").await, ["level 1"]);
    // Loading an old state over the other game's saves would not keep them first.
    assert!(desktop.agent.restore_version("Old", &old).await.is_err());
    assert_eq!(save(&desktop).as_deref(), Some("level 3"));
}

/// "Back up only" was chosen for the game under its old name, before an older agent began the second.
#[tokio::test]
async fn back_up_only_holds_whatever_name_the_game_goes_by() {
    let s = server().await;
    let (desktop, engine) = pc(&s, "desktop", BEFORE).await;
    play(&desktop, "level 1");
    sync(&desktop, "Old").await.unwrap();
    s.set_mode("Old", Some("backup"), &[&desktop]).await;
    let second = "New: { files: { <base>/saves: {} }, installDir: { TheGame: {} } }";
    let (deck, _) = pc(&s, "deck", second).await;
    play(&deck, "level 1");
    sync(&deck, "New").await.unwrap();

    engine.use_manifest(manifest(AFTER));
    assert_eq!(desktop.agent.games_to_follow().await, ["New"]);
    sync(&desktop, "New").await.unwrap();
    play(&deck, "level 2");
    sync(&deck, "New").await.unwrap();
    for name in ["Old", "New"] {
        sync(&desktop, name).await.unwrap();
        assert_eq!(save(&desktop).as_deref(), Some("level 1"), "{name}");
    }
    // Chosen for the game as it is called now.
    s.set_mode("New", Some("sync"), &[&desktop]).await;
    assert!(matches!(sync(&desktop, "New").await.unwrap(), Outcome::Loaded(_)));
}

#[tokio::test]
async fn a_game_the_manifest_dropped_is_said() {
    let s = server().await;
    let (desktop, engine) = pc(&s, "desktop", BEFORE).await;
    play(&desktop, "level 1");
    sync(&desktop, "Old").await.unwrap();
    assert_eq!(sync(&desktop, "Old").await.unwrap(), Outcome::UpToDate);

    for text in [GONE, "Old: { steam: { id: 7 } }"] {
        engine.use_manifest(manifest(text));
        play(&desktop, "level 2");
        assert!(sync(&desktop, "Old").await.is_err(), "{text}");
        let problem = desktop.agent.problem("Old");
        assert!(
            matches!(problem, Some(GameProblem::BackupFailed { .. })),
            "{problem:?}"
        );
        desktop.agent.client.presence(Some("Old")).await.unwrap();
        assert!(desktop.agent.after_session("Old", 60).await.is_err(), "{text}");
        let playing: Vec<(Option<String>,)> = sqlx::query_as("SELECT playing_game FROM devices")
            .fetch_all(&s.state.db)
            .await
            .unwrap();
        assert_eq!(playing, [(None,)], "it is not running any more");
    }
    assert_eq!(server_contents(&s, "Old").await, ["level 1"]);

    engine.set_custom_games(&[CustomGame {
        name: "Old".into(),
        files: vec!["<base>/saves".into()],
        install_dir: vec!["TheGame".into()],
        ..Default::default()
    }]);
    assert_eq!(sync(&desktop, "Old").await.unwrap(), Outcome::Uploaded);
    assert_eq!(desktop.agent.problem("Old"), None);
}

/// The person took its places away; that is no news.
#[tokio::test]
async fn a_custom_game_that_was_removed_is_no_problem() {
    let s = server().await;
    let (desktop, engine) = pc(&s, "desktop", GONE).await;
    engine.set_custom_games(&[CustomGame {
        name: "Indie".into(),
        files: vec!["<base>/saves".into()],
        install_dir: vec!["TheGame".into()],
        ..Default::default()
    }]);
    play(&desktop, "level 1");
    sync(&desktop, "Indie").await.unwrap();
    sync(&desktop, "Indie").await.unwrap();
    engine.set_custom_games(&[]);
    sync(&desktop, "Indie").await.unwrap();
    assert_eq!(desktop.agent.problem("Indie"), None);
}
