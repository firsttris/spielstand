//! Notifications: told once, again after a failure, and nothing before it lasted.

mod common;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU16, Ordering},
};

use axum::{
    Router,
    http::StatusCode,
    response::Redirect,
    routing::{any, post},
};
use chrono::{TimeDelta, Utc};
use common::{TestServer, start_with, version};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_server::notify::check_once;

const GAME: &str = "Hades II";

/// Takes messages and keeps them; answers with the status it is told to.
struct Receiver {
    url: String,
    got: Arc<Mutex<Vec<Value>>>,
    answer: Arc<AtomicU16>,
}

impl Receiver {
    fn take(&self) -> Vec<Value> {
        std::mem::take(&mut *self.got.lock().unwrap())
    }
}

async fn receiver() -> Receiver {
    let got: Arc<Mutex<Vec<Value>>> = Arc::default();
    let answer = Arc::new(AtomicU16::new(200));
    let (log, status) = (got.clone(), answer.clone());
    let take = move |body: String| {
        let (log, status) = (log.clone(), status.load(Ordering::Relaxed));
        async move {
            if status == 200 {
                log.lock().unwrap().push(serde_json::from_str(&body).unwrap());
            }
            StatusCode::from_u16(status).unwrap()
        }
    };
    let app = Router::new()
        .route("/", post(take.clone()))
        .route("/secret-topic", post(take));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    Receiver { url, got, answer }
}

async fn put(s: &TestServer, kind: &str, url: &str) -> (u16, Value) {
    let res = s
        .admin(Method::PUT, "/api/settings/notify")
        .json(&json!({ "kind": kind, "url": url, "language": "en" }))
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.json().await.unwrap())
}

async fn server(phone: &Receiver, kind: &str) -> TestServer {
    let s = start_with(|settings| settings.public_url = Some("https://saves.lan".into())).await;
    let (status, body) = put(&s, kind, &format!("{}/secret-topic", phone.url)).await;
    assert_eq!(status, 200, "{body}");
    s
}

/// Two PCs play on from nothing in common.
async fn conflict(s: &TestServer) {
    for name in ["desktop", "deck"] {
        let agent = s.pair(name).await;
        let (meta, blob) = version(s.dir.path(), GAME, name, None);
        s.upload_ok(&agent, &meta, &blob).await;
    }
}

#[tokio::test]
async fn a_conflict_is_told_once_with_its_page() {
    let phone = receiver().await;
    let s = server(&phone, "webhook").await;
    assert_eq!(phone.take()[0]["title"], "Notifications are on");

    let now = Utc::now();
    assert_eq!(check_once(&s.state, &s.http, now).await.unwrap(), 0);
    conflict(&s).await;
    assert_eq!(check_once(&s.state, &s.http, now).await.unwrap(), 1);
    let told = phone.take();
    assert_eq!(told[0]["url"], "https://saves.lan/games/Hades%20II");
    assert_eq!(
        told[0]["message"],
        "Hades II was played on two PCs. Choose which state continues."
    );
    assert_eq!(told[0]["notices"][0]["kind"], "conflict");
    assert_eq!(check_once(&s.state, &s.http, now).await.unwrap(), 0);
    assert!(phone.take().is_empty());
}

#[tokio::test]
async fn what_did_not_arrive_is_sent_again() {
    let phone = receiver().await;
    let s = server(&phone, "webhook").await;
    phone.take();
    conflict(&s).await;
    phone.answer.store(500, Ordering::Relaxed);
    let error = check_once(&s.state, &s.http, Utc::now()).await.unwrap_err();
    assert!(
        !format!("{error:#}").contains("secret-topic"),
        "the address is a secret: {error:#}"
    );
    phone.answer.store(200, Ordering::Relaxed);
    assert_eq!(check_once(&s.state, &s.http, Utc::now()).await.unwrap(), 1);
    assert_eq!(phone.take().len(), 1);
}

#[tokio::test]
async fn a_failing_mirror_is_told_after_an_hour_and_again_only_after_it_worked() {
    let phone = receiver().await;
    let s = server(&phone, "webhook").await;
    let mirror = |error: Option<&str>, ok: bool| {
        let mut status = s.state.mirror_status.lock().unwrap();
        status.enabled = true;
        status.last_error = error.map(str::to_string);
        status.last_ok = ok.then(Utc::now);
    };
    let start = Utc::now();
    let at = |minutes| check_once(&s.state, &s.http, start + TimeDelta::minutes(minutes));

    mirror(Some("no token"), false);
    assert_eq!(at(0).await.unwrap(), 0);
    assert_eq!(at(59).await.unwrap(), 0);
    assert_eq!(at(60).await.unwrap(), 1);
    // After a restart nothing is known until the first round is through.
    mirror(None, false);
    assert_eq!(at(61).await.unwrap(), 0);
    mirror(Some("no token"), false);
    assert_eq!(at(200).await.unwrap(), 0, "told already");
    mirror(None, true);
    assert_eq!(at(201).await.unwrap(), 0);
    mirror(Some("quota"), true);
    assert_eq!(at(202).await.unwrap(), 0);
    assert_eq!(at(262).await.unwrap(), 1);
}

#[tokio::test]
async fn a_pc_away_for_three_weeks_is_told() {
    let phone = receiver().await;
    let s = server(&phone, "webhook").await;
    phone.take();
    let deck = s.pair("deck").await;
    let seen = Utc::now();
    sqlx::query("UPDATE devices SET last_seen = ? WHERE id = ?")
        .bind(seen.to_rfc3339())
        .bind(&deck.device_id)
        .execute(&s.state.db)
        .await
        .unwrap();
    let after = |days| check_once(&s.state, &s.http, seen + TimeDelta::days(days));
    assert_eq!(after(20).await.unwrap(), 0);
    assert_eq!(after(21).await.unwrap(), 1);
    assert_eq!(
        phone.take()[0]["message"],
        "deck has not been connected for 21 days."
    );
    assert_eq!(after(30).await.unwrap(), 0);
}

#[tokio::test]
async fn an_ntfy_topic_goes_into_the_body_and_the_address_never_comes_back() {
    let phone = receiver().await;
    let s = server(&phone, "ntfy").await;
    assert_eq!(phone.take()[0]["topic"], "secret-topic");
    let status = s.detail("/api/settings/notify").await;
    assert_eq!(
        status,
        json!({ "kind": "ntfy", "host": "127.0.0.1", "lastError": null })
    );

    let res = s
        .admin(Method::DELETE, "/api/settings/notify")
        .send()
        .await
        .unwrap();
    assert_eq!(res.json::<Value>().await.unwrap()["kind"], Value::Null);
    conflict(&s).await;
    assert_eq!(check_once(&s.state, &s.http, Utc::now()).await.unwrap(), 0);
}

#[tokio::test]
async fn an_address_that_takes_no_message_is_not_kept() {
    let phone = receiver().await;
    phone.answer.store(403, Ordering::Relaxed);
    let s = start_with(|_| {}).await;
    let (status, body) = put(&s, "webhook", &phone.url).await;
    assert_eq!((status, &body["code"]), (502, &json!("notifyFailed")));
    let (status, body) = put(&s, "ntfy", "ntfy.sh/topic").await;
    assert_eq!((status, &body["code"]), (400, &json!("notifyAddressInvalid")));
    assert_eq!(s.detail("/api/settings/notify").await["kind"], Value::Null);
}

/// A redirect turns the message into a request for the page behind it, which often answers 200.
#[tokio::test]
async fn an_address_that_only_redirects_took_nothing() {
    let app = Router::new()
        .route("/secret-topic", post(async || Redirect::to("/elsewhere-secret")))
        .route("/", post(async || Redirect::permanent("/elsewhere-secret")))
        .route("/elsewhere-secret", any(async || "welcome"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/secret-topic", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    let s = start_with(|_| {}).await;
    for kind in ["webhook", "ntfy"] {
        let (status, body) = put(&s, kind, &url).await;
        assert_eq!((status, &body["code"]), (502, &json!("notifyFailed")), "{kind}");
        let detail = body["detail"].as_str().unwrap();
        assert!(
            detail.contains("redirects") && !detail.contains("secret"),
            "{detail}"
        );
    }
}
