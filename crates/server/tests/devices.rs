//! What the server notes about a device, and what ends when it is removed.

mod common;

use std::time::Duration;

use common::{TestAgent, TestServer, start};
use futures::StreamExt;
use reqwest::Method;
use spielstand_protocol::paths;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, http::HeaderValue};

type Live = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(s: &TestServer, a: &TestAgent) -> Live {
    let mut req = format!("{}{}", s.url.replacen("http", "ws", 1), paths::WS)
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "authorization",
        HeaderValue::from_str(&format!("Bearer {}", a.token)).unwrap(),
    );
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    // The settings come first: from then on the server counts the device as connected.
    ws.next().await.unwrap().unwrap();
    ws
}

#[tokio::test]
async fn removing_a_device_ends_its_live_connection() {
    let s = start().await;
    let (gone, stays) = (s.pair("gone").await, s.pair("stays").await);
    let (mut ws, mut other) = (connect(&s, &gone).await, connect(&s, &stays).await);

    let res = s
        .admin(Method::DELETE, &format!("/api/devices/{}", gone.device_id))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());

    let ended = async { while let Some(Ok(_)) = ws.next().await {} };
    tokio::time::timeout(Duration::from_secs(5), ended)
        .await
        .expect("the connection stayed open");
    assert!(!s.state.hub.is_online(&gone.device_id));
    assert!(s.state.hub.is_online(&stays.device_id));
    assert!(
        tokio::time::timeout(Duration::from_millis(200), other.next())
            .await
            .is_err(),
        "the other device's connection stays"
    );
}

async fn last_seen_after_a_request(
    s: &TestServer,
    a: &TestAgent,
    before: chrono::Duration,
) -> (String, String) {
    let set = spielstand_server::db::ts(chrono::Utc::now() - before);
    sqlx::query("UPDATE devices SET last_seen = ? WHERE id = ?")
        .bind(&set)
        .bind(&a.device_id)
        .execute(&s.state.db)
        .await
        .unwrap();
    let res = s.agent(a, Method::GET, paths::HEADS).send().await.unwrap();
    assert!(res.status().is_success());
    let (now,): (String,) = sqlx::query_as("SELECT last_seen FROM devices WHERE id = ?")
        .bind(&a.device_id)
        .fetch_one(&s.state.db)
        .await
        .unwrap();
    (set, now)
}

#[tokio::test]
async fn when_a_device_was_seen_is_written_once_a_minute() {
    let s = start().await;
    let a = s.pair("pc").await;
    let (set, now) = last_seen_after_a_request(&s, &a, chrono::Duration::seconds(20)).await;
    assert_eq!(set, now, "written a moment ago");
    let (set, now) = last_seen_after_a_request(&s, &a, chrono::Duration::seconds(90)).await;
    assert!(now > set);
    // The server's clock was ahead and is right again.
    let (set, now) = last_seen_after_a_request(&s, &a, chrono::Duration::days(-3)).await;
    assert!(now < set);
}

async fn rename(s: &TestServer, a: &TestAgent, name: &str) -> (u16, serde_json::Value) {
    let res = s
        .admin(Method::PUT, &format!("/api/devices/{}/name", a.device_id))
        .json(&serde_json::json!({ "name": name }))
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.json().await.unwrap_or_default())
}

async fn names(s: &TestServer) -> Vec<String> {
    let devices = s.detail("/api/devices").await;
    let mut names: Vec<String> = devices
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_device_gets_a_name_of_its_own() {
    let s = start().await;
    let (a, b) = (s.pair("bazzite").await, s.pair("steamdeck").await);
    assert_eq!(rename(&s, &a, "  Wohnzimmer ").await.0, 200);
    assert_eq!(names(&s).await, ["Wohnzimmer", "steamdeck"]);

    let (status, body) = rename(&s, &b, "Wohnzimmer").await;
    assert_eq!((status, &body["code"]), (409, &"deviceNameTaken".into()));
    assert_eq!(rename(&s, &b, "  ").await.0, 400);
    assert_eq!(rename(&s, &b, "steamdeck").await.0, 200, "its own name is free");
}

#[tokio::test]
async fn a_name_from_the_web_ui_survives_pairing_again() {
    let s = start().await;
    let a = s.pair("bazzite").await;
    rename(&s, &a, "Wohnzimmer").await;
    let previous = Some(spielstand_protocol::PreviousPairing {
        device_id: a.device_id.clone(),
        token: a.token.clone(),
        keep_name: true,
    });
    s.pair_again("bazzite", previous).await;
    assert_eq!(names(&s).await, ["Wohnzimmer"]);
}

#[tokio::test]
async fn a_pairing_code_says_which_device_was_paired_with_it() {
    let s = start().await;
    let (first, unused) = (s.pair_code().await, s.pair_code().await);
    let paired = async |code: &str| s.detail(&format!("/api/pair-codes/{code}")).await["paired"].clone();
    assert!(paired(&first).await.is_null());
    let a = s.pair_with(&first, "bazzite", None).await;
    assert_eq!(paired(&first).await, "bazzite");

    // A device the page knows already counts as well, under the name it keeps.
    let again = s.pair_code().await;
    let previous = Some(spielstand_protocol::PreviousPairing {
        device_id: a.device_id,
        token: a.token,
        keep_name: true,
    });
    s.pair_with(&again, "other", previous).await;
    assert_eq!(paired(&again).await, "bazzite");
    assert!(paired(&unused).await.is_null());
    assert_eq!(s.detail("/api/pair-codes/AAA-AAA").await["code"], "notFound");
}
