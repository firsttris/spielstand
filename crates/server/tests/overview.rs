//! What the overview's list of games says about the PCs.

mod common;

use common::{TestAgent, TestServer, start, version};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_protocol::paths;

const GAME: &str = "Hollow Knight";

async fn report(s: &TestServer, agent: &TestAgent, problem: Value) {
    report_of(s, agent, problem, false).await;
}

async fn report_of(s: &TestServer, agent: &TestAgent, problem: Value, absent: bool) {
    let game = json!({
        "game": GAME, "location": null, "prefix": null, "source": null,
        "effectiveMode": "sync", "foreignSync": null, "problem": problem,
        "absent": absent,
    });
    let res = s
        .agent(agent, Method::POST, paths::REPORT)
        .json(&json!({ "stellwerkAgent": false, "laufzeit": false, "games": [game] }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
}

async fn stuck(s: &TestServer) -> Value {
    s.detail("/api/games").await[0]["stuck"].clone()
}

#[tokio::test]
async fn a_game_names_the_pcs_where_a_person_has_to_act() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;
    let (v1, blob) = version(s.dir.path(), GAME, "one", None);
    s.upload_ok(&desktop, &v1, &blob).await;
    assert_eq!(stuck(&s).await, json!([]), "nothing reported yet");

    report(&s, &desktop, Value::Null).await;
    for problem in [
        json!({ "kind": "noPrefix" }),
        json!({ "kind": "severalPrefixes", "candidates": ["/a", "/b"] }),
        json!({ "kind": "failed", "message": "disk full" }),
    ] {
        report(&s, &deck, problem.clone()).await;
        assert_eq!(stuck(&s).await, json!(["deck"]), "{problem}");
    }

    report(&s, &deck, Value::Null).await;
    assert_eq!(stuck(&s).await, json!([]), "settled");

    report(&s, &deck, json!({ "kind": "noPrefix" })).await;
    let removed = s
        .admin(Method::DELETE, &format!("/api/devices/{}", deck.device_id))
        .send()
        .await
        .unwrap();
    assert!(removed.status().is_success());
    assert_eq!(stuck(&s).await, json!([]), "a removed PC needs nothing any more");
}

#[tokio::test]
async fn a_game_that_is_not_on_a_pc_needs_nobody() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;
    let (v1, blob) = version(s.dir.path(), GAME, "one", None);
    s.upload_ok(&desktop, &v1, &blob).await;

    report_of(&s, &deck, json!({ "kind": "noPrefix" }), true).await;
    assert_eq!(stuck(&s).await, json!([]));
    let detail = s.detail(&format!("/api/games/{GAME}")).await;
    let deck_row = &detail["locations"][1]["report"];
    assert_eq!(
        deck_row["problem"]["kind"], "noPrefix",
        "the game's page still takes a prefix"
    );
    assert_eq!(deck_row["absent"], true);
}

#[tokio::test]
async fn a_hidden_game_is_marked_not_counted_and_still_backed_up() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let (v1, blob) = version(s.dir.path(), "Benchmark", "one", None);
    s.upload_ok(&a, &v1, &blob).await;
    let hide = async |hidden: bool| {
        let body = serde_json::json!({ "hidden": hidden });
        let path = "/api/games/Benchmark/hidden";
        let res = s.admin(reqwest::Method::PUT, path).json(&body).send().await;
        assert!(res.unwrap().status().is_success());
    };
    hide(true).await;
    assert_eq!(s.detail("/api/games").await[0]["hidden"], true);
    assert_eq!(s.detail("/api/games/Benchmark").await["hidden"], true);
    assert_eq!(s.detail("/api/overview").await["games"], 0);

    let (v2, blob) = version(s.dir.path(), "Benchmark", "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &blob).await;
    assert_eq!(
        s.detail("/api/games/Benchmark").await["head"],
        serde_json::json!(v2.id)
    );
    hide(false).await;
    assert_eq!(s.detail("/api/games").await[0]["hidden"], false);
}
