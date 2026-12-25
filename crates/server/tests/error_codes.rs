//! Every refusal carries a stable code next to its text: the web UI chooses its words by the code,
//! the agent and older clients keep reading the text.

mod common;

use common::{TestServer, seen, start, version};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_protocol::{paths, refusals};

const GAME: &str = "Elden Ring";
const GAME_PATH: &str = "/api/games/Elden%20Ring";

async fn refused(s: &TestServer, method: Method, path: &str, body: Value) -> (u16, Value) {
    let res = s.admin(method, path).json(&body).send().await.unwrap();
    (res.status().as_u16(), res.json().await.unwrap())
}

#[tokio::test]
async fn a_load_that_cannot_be_done_says_why_by_code() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let (v1, blob) = version(s.dir.path(), GAME, "one", None);
    s.upload_ok(&a, &v1, &blob).await;
    let shown = s.detail(GAME_PATH).await;
    let restore = format!("{GAME_PATH}/restore");

    let load = json!({ "version": v1.id, "device": a.device_id, "seen": seen(&shown) });
    let (status, body) = refused(&s, Method::POST, &restore, load).await;
    assert_eq!((status, &body["code"]), (409, &json!("deviceOffline")));
    assert_eq!(
        body["error"], "Das Gerät ist nicht verbunden",
        "the text stays as it was"
    );

    let (v2, blob) = version(s.dir.path(), GAME, "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &blob).await;
    let choice = json!({ "version": v1.id, "seen": seen(&shown) });
    let (status, body) = refused(&s, Method::POST, &format!("{GAME_PATH}/resolve"), choice).await;
    assert_eq!((status, &body["code"]), (409, &json!("stateChanged")));
    assert_eq!(body["error"], refusals::CHANGED);
}

#[tokio::test]
async fn a_refused_path_is_named_next_to_the_code() {
    let s = start().await;
    let game = json!({ "name": "Tiny Farm", "files": ["<home>/*"], "extend": false });
    let (status, body) = refused(&s, Method::PUT, "/api/custom-games", game).await;
    assert_eq!((status, &body["code"]), (400, &json!("customTooBroad")));
    assert_eq!(body["detail"], "<home>/*");
}

#[tokio::test]
async fn general_refusals_have_a_code_too() {
    let s = start().await;
    let (status, body) = refused(&s, Method::POST, "/api/alerts/7/dismiss", json!({})).await;
    assert_eq!((status, &body["code"]), (404, &json!("notFound")));

    let res = reqwest::get(format!("{}/api/games", s.url)).await.unwrap();
    assert_eq!(res.status(), 401);
    let body: Value = res.json().await.unwrap();
    assert_eq!(
        body,
        json!({ "error": "unauthorized", "code": "unauthorized", "detail": null })
    );
}

/// The agent forgets a report that is answered 400: only one that can never be right may be.
#[tokio::test]
async fn an_overwrite_the_server_cannot_store_now_is_no_fault_of_the_report() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let (v1, blob) = version(s.dir.path(), GAME, "one", None);
    s.upload_ok(&a, &v1, &blob).await;
    let (v2, blob) = version(s.dir.path(), GAME, "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &blob).await;
    let report = async |game: &str, lost: &str| {
        let body = json!({ "game": game, "lost": lost, "found": v1.id });
        let req = s.agent(&a, Method::POST, paths::OVERWRITES).json(&body);
        req.send().await.unwrap().status().as_u16()
    };
    assert_eq!(report(GAME, "20200101T000000000Z-000000000000").await, 400);
    assert_eq!(report("Hades", &v2.id).await, 400);

    let db = |sql: &'static str| sqlx::query(sql).execute(&s.state.db);
    db("ALTER TABLE alerts RENAME TO away").await.unwrap();
    assert_eq!(report(GAME, &v2.id).await, 500);
    db("ALTER TABLE away RENAME TO alerts").await.unwrap();
    assert_eq!(report(GAME, &v2.id).await, 200);
}
