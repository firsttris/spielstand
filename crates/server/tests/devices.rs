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
