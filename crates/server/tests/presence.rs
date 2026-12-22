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

/// Sets when the server last heard of the PC.
async fn last_heard(s: &TestServer, a: &TestAgent, ago: chrono::Duration) {
    sqlx::query("UPDATE devices SET last_seen = ? WHERE id = ?")
        .bind(spielstand_server::db::ts(chrono::Utc::now() - ago))
        .bind(&a.device_id)
        .execute(&s.state.db)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_session_after_one_that_never_ended_is_a_new_one() {
    let s = start().await;
    let a = s.pair("deck").await;
    plays(&s, &a, Some(GAME)).await;
    let since = device(&s).await["playingSince"].clone();
    // The battery was empty: nobody said that the game ended. The next day the PC is back, and a
    // while later the game starts.
    last_heard(&s, &a, chrono::Duration::hours(20)).await;
    let heads = s.agent(&a, Method::GET, paths::HEADS).send().await;
    assert!(heads.unwrap().status().is_success());
    tokio::time::sleep(Duration::from_millis(20)).await;
    plays(&s, &a, Some(GAME)).await;
    assert_ne!(device(&s).await["playingSince"], since, "since yesterday");
}

#[tokio::test]
async fn a_silent_connection_ends_although_the_clock_was_set_back() {
    let s = start_with(|settings| settings.silence = SILENCE).await;
    let a = s.pair("deck").await;
    let _ws = connect(&s, &a).await;
    last_heard(&s, &a, chrono::Duration::hours(-2)).await;
    tokio::time::sleep(SILENCE * 4).await;
    assert_eq!(device(&s).await["online"], false);
}

#[tokio::test]
async fn a_silent_connection_ends_although_a_message_to_it_is_stuck() {
    let s = start_with(|settings| settings.silence = SILENCE).await;
    let a = s.pair("deck").await;
    let _ws = connect(&s, &a).await;
    // More than the network takes from a PC that reads nothing.
    let game = "x".repeat(1024 * 1024);
    for _ in 0..32 {
        s.state.hub.send(
            &a.device_id,
            spielstand_protocol::ServerMessage::BackUp { game: game.clone() },
        );
    }
    tokio::time::sleep(SILENCE * 4).await;
    assert_eq!(device(&s).await["online"], false);
}

#[tokio::test]
async fn a_pc_that_uploads_for_long_stays_connected() {
    let s = start_with(|settings| settings.silence = SILENCE).await;
    let a = s.pair("deck").await;
    let _ws = connect(&s, &a).await;
    let (v1, blob) = version(s.dir.path(), GAME, "one", None);
    let mut body = spielstand_server::framing::encode_prefix(&serde_json::to_vec(&v1).unwrap());
    body.extend(std::fs::read(blob).unwrap());
    let pieces: Vec<Vec<u8>> = body.chunks(body.len().div_ceil(12)).map(<[u8]>::to_vec).collect();
    let slow = futures::stream::iter(pieces).then(|piece| async move {
        tokio::time::sleep(SILENCE / 3).await;
        Ok::<_, std::io::Error>(piece)
    });
    let upload = s
        .agent(&a, Method::POST, paths::VERSIONS)
        .body(reqwest::Body::wrap_stream(slow))
        .send();
    let (uploaded, ()) = tokio::join!(upload, async {
        tokio::time::sleep(SILENCE * 3).await;
        assert_eq!(device(&s).await["online"], true, "it sends all the time");
    });
    assert!(uploaded.unwrap().status().is_success());
}

#[tokio::test]
async fn a_pc_that_downloads_for_long_stays_connected() {
    let s = start_with(|settings| settings.silence = SILENCE).await;
    let a = s.pair("deck").await;
    // More than the network holds between the server and a slow PC, and nothing to compress.
    let save: String = (0u64..1_500_000)
        .map(|i| {
            format!(
                "{:016x}",
                i.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29) ^ (i << 40)
            )
        })
        .collect();
    let (v1, blob) = version(s.dir.path(), GAME, &save, None);
    s.upload_ok(&a, &v1, &blob).await;
    let _ws = connect(&s, &a).await;
    let path = paths::version_blob(&v1.id);
    let mut package = s.agent(&a, Method::GET, &path).send().await.unwrap();
    let started = tokio::time::Instant::now();
    let mut received = 0;
    while received < v1.blob_size {
        let piece = package.chunk().await.unwrap().expect("cut off");
        received += piece.len() as u64;
        // Six times as long as a silent PC would be waited for.
        let due = (SILENCE * 6).mul_f64(received as f64 / v1.blob_size as f64);
        tokio::time::sleep_until(started + due).await;
        if started.elapsed() < SILENCE * 3 {
            continue;
        }
        assert_eq!(device(&s).await["online"], true, "it receives all the time");
        return;
    }
}

/// What `ws` was told about games' states, until nothing comes any more.
async fn told(ws: &mut Socket) -> Vec<String> {
    let mut types = vec![];
    while let Ok(Some(Ok(message))) = tokio::time::timeout(Duration::from_millis(300), ws.next()).await {
        if let Message::Text(text) = message {
            let message: Value = serde_json::from_str(&text).unwrap();
            types.push(message["type"].as_str().unwrap().to_string());
        }
    }
    types.retain(|t| t == "newHead" || t == "restore");
    types
}

/// Told twice, the PC loads twice, and the second load replaces what was played after the first.
#[tokio::test]
async fn the_pc_a_version_is_loaded_on_is_told_once() {
    let s = start().await;
    let deck = s.pair("deck").await;
    let desktop = s.pair("desktop").await;
    let (v1, b1) = version(s.dir.path(), GAME, "one", None);
    s.upload_ok(&deck, &v1, &b1).await;
    let (v2, b2) = version(s.dir.path(), GAME, "two", Some(&v1.id));
    s.upload_ok(&deck, &v2, &b2).await;
    let mut on_deck = connect(&s, &deck).await;
    let mut on_desktop = connect(&s, &desktop).await;
    let shown = s.detail(DETAIL).await;
    let res = s
        .admin(Method::POST, "/api/games/Hades/restore")
        .json(&json!({ "device": deck.device_id, "version": v1.id, "seen": seen(&shown) }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    assert_eq!(told(&mut on_deck).await, ["restore"]);
    assert_eq!(told(&mut on_desktop).await, ["newHead"]);
}
