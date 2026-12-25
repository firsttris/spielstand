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

/// The password is changed while a login with the old one is being checked: by then every session
/// was ended, and this one would stay for whoever knew the old password.
#[test]
fn a_login_with_the_old_password_does_not_outlive_its_change() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let s = start().await;
        let new = spielstand_server::auth::hash_password(NEW).unwrap();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let blocker = tokio::task::spawn_blocking(move || held.recv());
        let changed = async {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            sqlx::query("UPDATE admin SET password_hash = ?")
                .bind(new)
                .execute(&s.state.db)
                .await
                .unwrap();
            release.send(()).unwrap();
        };
        let ((status, cookie), ()) = tokio::join!(login(&s, OLD), changed);
        blocker.await.unwrap().unwrap();
        assert_eq!((status, cookie), (401, None));
        assert_eq!(login(&s, NEW).await.0, 200);
    });
}

async fn pair_code(s: &TestServer) -> String {
    let res = s.admin(Method::POST, "/api/pair-codes").send().await.unwrap();
    let body: Value = res.json().await.unwrap();
    body["code"].as_str().unwrap().to_string()
}

async fn pair(s: &TestServer, code: &str) -> u16 {
    let device = json!({ "code": code, "name": "pc", "hostname": "pc", "os": "linux", "agentVersion": "t" });
    let url = format!("{}{}", s.url, spielstand_protocol::paths::PAIR);
    let res = s.http.post(url).json(&device).send().await.unwrap();
    res.status().as_u16()
}

/// Whoever used the old password may have made one, and it would let in a device of theirs.
#[tokio::test]
async fn a_pairing_code_from_before_the_change_is_no_longer_taken() {
    let s = start().await;
    let code = pair_code(&s).await;
    assert_eq!(change(&s, OLD, NEW).await.0, 200);
    assert_eq!(pair(&s, &code).await, 401);
    let code = pair_code(&s).await;
    assert_eq!(pair(&s, &code).await, 200);
}

#[tokio::test]
async fn a_reset_ends_sessions_and_pairing_codes() {
    let s = start().await;
    let code = pair_code(&s).await;
    spielstand_server::auth::reset_password(&s.state.db, NEW)
        .await
        .unwrap();
    let res = s.admin(Method::GET, "/api/games").send().await.unwrap();
    assert_eq!(res.status(), 401);
    assert_eq!(pair(&s, &code).await, 401);
    assert_eq!((login(&s, OLD).await.0, login(&s, NEW).await.0), (401, 200));
}
