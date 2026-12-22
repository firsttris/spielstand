//! Who is connected and who plays: what the server believes ends with the PC's signs of life.

mod common;

use std::time::Duration;

use common::*;
use futures::{SinkExt, StreamExt};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_protocol::paths;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const GAME: &str = "Hades";
const DETAIL: &str = "/api/games/Hades";
const SILENCE: Duration = Duration::from_millis(600);

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect(s: &TestServer, a: &TestAgent) -> Socket {
    let mut req = format!("{}{}", s.url.replace("http", "ws"), paths::WS)
        .into_client_request()
        .unwrap();
    req.headers_mut()
        .insert("authorization", format!("Bearer {}", a.token).parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    ws.next().await.unwrap().unwrap(); // the settings: the connection is known
    ws
}

async fn plays(s: &TestServer, a: &TestAgent, game: Option<&str>) {
    let res = s
        .agent(a, Method::POST, paths::PRESENCE)
        .json(&json!({ "game": game }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
}

async fn device(s: &TestServer) -> Value {
    s.detail("/api/devices").await[0].clone()
}

#[tokio::test]
async fn a_version_is_not_loaded_on_a_pc_that_plays_the_game_and_the_current_state_stays() {
    let s = start().await;
    let a = s.pair("deck").await;
    let (v1, b1) = version(s.dir.path(), GAME, "one", None);
    s.upload_ok(&a, &v1, &b1).await;
    let (v2, b2) = version(s.dir.path(), GAME, "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &b2).await;
    let _ws = connect(&s, &a).await;
    let shown = s.detail(DETAIL).await;
    let load = || async {
        let res = s
            .admin(Method::POST, "/api/games/Hades/restore")
            .json(&json!({ "device": a.device_id, "version": v1.id, "seen": seen(&shown) }))
            .send()
            .await
            .unwrap();
        (res.status().as_u16(), res.text().await.unwrap())
    };

    plays(&s, &a, Some(GAME)).await;
    let (status, body) = load().await;
    assert_eq!(status, 409);
    assert!(body.contains("\"code\":\"devicePlaying\""), "{body}");
    assert_eq!(s.detail(DETAIL).await["head"], v2.id);

    plays(&s, &a, Some("Another game")).await;
    assert_eq!(load().await.0, 200);
    assert_eq!(s.detail(DETAIL).await["head"], v1.id);
}

#[tokio::test]
async fn a_connection_without_a_sign_of_life_ends() {
    let s = start_with(|settings| settings.silence = SILENCE).await;
    let a = s.pair("deck").await;
    let mut ws = connect(&s, &a).await;
    // Pings keep it, and so do the PC's requests while it is too busy to ping.
    for step in 0..6 {
        tokio::time::sleep(SILENCE / 2).await;
        match step % 4 {
            0 | 1 => ws.send(Message::Text(r#"{"type":"ping"}"#.into())).await.unwrap(),
            _ => {
                let settings = s.agent(&a, Method::GET, paths::SETTINGS).send().await;
                assert!(settings.unwrap().status().is_success());
            }
        }
        assert_eq!(device(&s).await["online"], true, "step {step}");
    }
    tokio::time::sleep(SILENCE * 3).await;
    assert_eq!(device(&s).await["online"], false, "nothing came for too long");
}

#[tokio::test]
async fn saying_again_what_a_pc_plays_changes_nothing() {
    let s = start().await;
    let a = s.pair("deck").await;
    plays(&s, &a, None).await;
    plays(&s, &a, Some(GAME)).await;
    let since = device(&s).await["playingSince"].clone();
    assert!(since.is_string());
    tokio::time::sleep(Duration::from_millis(20)).await;
    plays(&s, &a, Some(GAME)).await;
    assert_eq!(device(&s).await["playingSince"], since);
    plays(&s, &a, None).await;
    plays(&s, &a, None).await;
    let activity = s.detail("/api/activity").await;
    let kinds: Vec<&str> = activity
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["kind"].as_str())
        .filter(|k| ["started", "stopped"].contains(k))
        .collect();
    assert_eq!(kinds, ["stopped", "started"], "one session");
}
