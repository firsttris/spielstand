//! The password is changed by whoever knows it, and that ends every other session.

mod common;

use common::{TestServer, start};
use reqwest::Method;
use serde_json::{Value, json};

const OLD: &str = common::PASSWORD;
const NEW: &str = "another good password";

async fn change(s: &TestServer, current: &str, new: &str) -> (u16, Value) {
    let body = json!({ "current": current, "new": new });
    let res = s
        .admin(Method::PUT, "/api/password")
        .json(&body)
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.json().await.unwrap_or_default())
}

/// The status, and the session's cookie when there is one.
async fn login(s: &TestServer, password: &str) -> (u16, Option<String>) {
    let res = s
        .http
        .post(format!("{}/api/login", s.url))
        .json(&json!({ "password": password }))
        .send()
        .await
        .unwrap();
    let cookie = res.headers().get("set-cookie").map(|c| {
        let c = c.to_str().unwrap();
        c.split(';').next().unwrap().to_string()
    });
    (res.status().as_u16(), cookie)
}

#[tokio::test]
async fn a_new_password_counts_at_once_and_ends_the_other_sessions() {
    let s = start().await;
    let other = login(&s, OLD).await.1.unwrap();
    let games = async |cookie: &str| {
        let req = s
            .http
            .get(format!("{}/api/games", s.url))
            .header("cookie", cookie);
        req.send().await.unwrap().status().as_u16()
    };
    assert_eq!(games(&other).await, 200);

    assert_eq!(change(&s, OLD, NEW).await.0, 200);
    assert_eq!(games(&other).await, 401);
    assert_eq!(s.detail("/api/games").await, json!([]), "the own session stays");
    assert_eq!(login(&s, OLD).await.0, 401);
    assert_eq!(login(&s, NEW).await.0, 200);
}

#[tokio::test]
async fn without_the_current_password_nothing_changes() {
    let s = start().await;
    let (status, body) = change(&s, "a guess", NEW).await;
    assert_eq!((status, &body["code"]), (400, &json!("passwordWrong")));
    let (status, body) = change(&s, OLD, "short").await;
    assert_eq!((status, &body["code"]), (400, &json!("passwordTooShort")));
    assert_eq!(login(&s, OLD).await.0, 200);
}

#[tokio::test]
async fn guesses_are_counted_like_logins() {
    let s = start().await;
    let mut last = 0;
    for _ in 0..30 {
        last = change(&s, "a guess", NEW).await.0;
        if last == 429 {
            break;
        }
    }
    assert_eq!(last, 429);
}
