//! Custom games and what a device may decide for itself, against a real server: a device's
//! proposal is in effect only there until the web UI takes it over.

mod common;

use common::{TestAgent, TestServer, start};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use spielstand_protocol::{AgentSettings, CustomGameRow, SaveMode, paths};

const INDIE: &str = "Indie Game";

fn indie(path: &str) -> Value {
    json!({ "name": INDIE, "files": [path] })
}

async fn settings(s: &TestServer, a: &TestAgent) -> AgentSettings {
    s.agent(a, Method::GET, paths::SETTINGS)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn propose(s: &TestServer, a: &TestAgent, game: &Value) -> reqwest::Response {
    s.agent(a, Method::POST, paths::CUSTOM_GAMES)
        .json(game)
        .send()
        .await
        .unwrap()
}

async fn take_over(s: &TestServer, shown: &CustomGameRow) -> reqwest::Response {
    s.admin(Method::POST, "/api/custom-games/Indie%20Game/take-over")
        .json(&json!({ "changedAt": shown.changed_at }))
        .send()
        .await
        .unwrap()
}

async fn rows(s: &TestServer) -> Vec<CustomGameRow> {
    s.admin(Method::GET, "/api/custom-games")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

#[tokio::test]
async fn a_proposal_is_in_effect_only_on_its_device_until_it_is_taken_over() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;

    let res = propose(&s, &desktop, &indie(" <xdgData>/Indie/saves ")).await;
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    let mine: AgentSettings = res.json().await.unwrap();
    assert_eq!(mine.custom_games.len(), 1);
    assert_eq!(mine.custom_games[0].files, ["<xdgData>/Indie/saves"], "trimmed");
    assert_eq!(mine.proposed_games, [INDIE]);
    assert!(
        settings(&s, &deck).await.custom_games.is_empty(),
        "not on the deck yet"
    );

    let listed = rows(&s).await;
    assert_eq!(listed[0].proposed_by_name.as_deref(), Some("desktop"));

    // Neither the deck nor the desktop can change what the other one may change.
    let res = propose(&s, &deck, &indie("<xdgData>/Elsewhere")).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let res = s
        .agent(&deck, Method::DELETE, &paths::custom_game(INDIE))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);

    assert!(take_over(&s, &listed[0]).await.status().is_success());
    let on_deck = settings(&s, &deck).await;
    assert_eq!(on_deck.custom_games.len(), 1, "taken over: on every device");
    assert!(on_deck.proposed_games.is_empty());
    assert!(settings(&s, &desktop).await.proposed_games.is_empty());

    // Once it is every device's, only the web UI changes or removes it.
    let res = propose(&s, &desktop, &indie("<xdgData>/Indie/other")).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    let res = s
        .admin(Method::DELETE, "/api/custom-games/Indie%20Game")
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    assert!(settings(&s, &deck).await.custom_games.is_empty());

    let activity: Value = s
        .admin(Method::GET, "/api/activity")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let changes = activity
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["kind"] == "customGameChanged")
        .count();
    assert_eq!(changes, 3, "proposed, taken over, removed");
}

#[tokio::test]
async fn only_the_proposal_the_page_showed_is_taken_over() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;
    propose(&s, &desktop, &indie("<xdgData>/Indie")).await;
    let shown = rows(&s).await.remove(0);
    // `changedAt` counts milliseconds.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let res = propose(&s, &desktop, &indie("<xdgData>/Elsewhere")).await;
    assert!(res.status().is_success());

    let res = take_over(&s, &shown).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert_eq!(res.json::<Value>().await.unwrap()["code"], "stateChanged");
    assert!(settings(&s, &deck).await.custom_games.is_empty(), "nobody saw it");

    let shown = rows(&s).await.remove(0);
    assert!(take_over(&s, &shown).await.status().is_success());
    assert_eq!(
        settings(&s, &deck).await.custom_games[0].files,
        ["<xdgData>/Elsewhere"]
    );
    let res = s
        .agent(&desktop, Method::DELETE, &paths::custom_game(INDIE))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT, "every device's now");
    let removed = s.admin(Method::DELETE, "/api/custom-games/Indie%20Game").send();
    assert!(removed.await.unwrap().status().is_success());
    assert_eq!(take_over(&s, &shown).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_device_withdraws_its_own_proposal_and_the_web_ui_adds_for_everyone() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;
    assert!(
        propose(&s, &desktop, &indie("<home>/Indie"))
            .await
            .status()
            .is_success()
    );
    let res = s
        .agent(&desktop, Method::DELETE, &paths::custom_game(INDIE))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    assert!(rows(&s).await.is_empty());

    let res = s
        .admin(Method::PUT, "/api/custom-games")
        .json(&json!({ "name": "Hades", "files": ["<home>/Games/Hades/saves"], "extend": true }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    for device in [&desktop, &deck] {
        let got = settings(&s, device).await;
        assert!(got.custom_games[0].extend);
        assert!(got.proposed_games.is_empty());
    }
}

#[tokio::test]
async fn paths_that_catch_too_much_are_refused_from_both_sides() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    for path in [
        "<home>/*",
        "/home/t/.ssh",
        "<home>/.ssh/id_ed25519",
        "<home>/a/../b",
    ] {
        let res = propose(&s, &desktop, &indie(path)).await;
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{path}");
        let res = s
            .admin(Method::PUT, "/api/custom-games")
            .json(&indie(path))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST, "{path}");
    }
    assert!(rows(&s).await.is_empty());
}

#[tokio::test]
async fn a_device_chooses_its_own_prefix_and_only_ever_switches_syncing_off() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;

    let res = s
        .agent(&desktop, Method::PUT, paths::PREFIX)
        .json(&json!({ "game": "Hades", "prefix": "/home/t/Games/Hades/pfx" }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    let mine: AgentSettings = res.json().await.unwrap();
    assert_eq!(mine.prefix_choices["Hades"], "/home/t/Games/Hades/pfx");
    assert!(
        settings(&s, &deck).await.prefix_choices.is_empty(),
        "only for itself"
    );
    let res = s
        .agent(&desktop, Method::PUT, paths::PREFIX)
        .json(&json!({ "game": "Hades", "prefix": "relative" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = s
        .agent(&desktop, Method::POST, paths::BACKUP_ONLY)
        .json(&json!({ "game": "Hades" }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    assert_eq!(settings(&s, &deck).await.game_modes["Hades"], SaveMode::Backup);
}

#[tokio::test]
async fn a_device_proposes_only_games_nobody_knows_yet() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let (v1, b1) = common::version(s.dir.path(), INDIE, "one", None);
    s.upload_ok(&desktop, &v1, &b1).await;
    let res = propose(&s, &desktop, &indie("<xdgData>/Indie")).await;
    assert_eq!(res.status(), StatusCode::CONFLICT, "it has versions already");
    let error: Value = res.json().await.unwrap();
    assert_eq!(error["error"], spielstand_protocol::refusals::KNOWN_GAME);

    let fresh = json!({ "name": "Fresh", "files": ["<xdgData>/Fresh"] });
    assert!(propose(&s, &desktop, &fresh).await.status().is_success());
    let (v, b) = common::version(s.dir.path(), "Fresh", "one", None);
    s.upload_ok(&desktop, &v, &b).await;
    let changed = json!({ "name": "Fresh", "files": ["<xdgData>/Fresh/saves"] });
    assert!(
        propose(&s, &desktop, &changed).await.status().is_success(),
        "its own proposal with its own versions may change"
    );
    let extended = json!({ "name": INDIE, "files": ["<xdgData>/IndieExtra"], "extend": true });
    assert!(
        propose(&s, &desktop, &extended).await.status().is_success(),
        "a device may propose extending a known game"
    );
    assert_eq!(
        propose(&s, &desktop, &indie("<xdgData>/IndieExtra"))
            .await
            .status(),
        StatusCode::CONFLICT,
        "an --extend proposal cannot be flipped to a new-game proposal when versions exist"
    );
    let deck = s.pair("deck").await;
    let other_extend = propose(&s, &deck, &extended).await;
    assert_eq!(other_extend.status(), StatusCode::CONFLICT);
    let error: Value = other_extend.json().await.unwrap();
    assert_eq!(error["error"], spielstand_protocol::refusals::OTHER_DEVICE);

    let (v2, b2) = common::version(s.dir.path(), INDIE, "two", Some(&v1.id));
    let out = s.upload_ok(&desktop, &v2, &b2).await;
    assert_eq!(
        out.head.as_deref(),
        Some(v1.id.as_str()),
        "an unapproved --extend proposal must not advance the head"
    );
    let promoted: spielstand_protocol::PromoteOutcome = s
        .agent(&desktop, Method::POST, &paths::version_promote(&v2.id))
        .json(&json!({ "expectedHead": v1.id }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        !promoted.promoted && promoted.head.as_deref() == Some(v1.id.as_str()),
        "an unapproved --extend proposal cannot promote a version to head"
    );

    let shown = rows(&s)
        .await
        .into_iter()
        .find(|r| r.game.name == INDIE)
        .expect("extended proposal listed");
    assert!(take_over(&s, &shown).await.status().is_success());

    let after_every = propose(&s, &deck, &extended).await;
    assert_eq!(after_every.status(), StatusCode::CONFLICT);
    let error: Value = after_every.json().await.unwrap();
    assert_eq!(error["error"], spielstand_protocol::refusals::EVERY_DEVICE);

    let (v3, b3) = common::version(s.dir.path(), INDIE, "three", Some(&v1.id));
    let out = s.upload_ok(&desktop, &v3, &b3).await;
    assert_eq!(
        out.head.as_deref(),
        Some(v3.id.as_str()),
        "after take-over, uploads advance the head again"
    );
}
