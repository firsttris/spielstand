//! What a request may cost the server before it knows who asks: little memory, and no password
//! hashed on the threads that answer everyone else.

mod common;

use std::time::Duration;

use common::*;
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_core::pack::sha256_hex;
use spielstand_protocol::paths;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

/// Announces a gigabyte, sends `sent` bytes of it and waits for the answer.
async fn endless(s: &TestServer, path: &str, headers: &str, sent: usize) -> (String, Value) {
    let mut stream = TcpStream::connect(s.url.strip_prefix("http://").unwrap())
        .await
        .unwrap();
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\n{headers}\
         Content-Length: 1073741824\r\n\r\n{{\"password\":\""
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    // The server may hang up before it took everything.
    let _ = stream.write_all(&vec![b'a'; sent]).await;
    let mut answer = vec![];
    let mut buffer = [0; 4096];
    let wait = Duration::from_secs(5);
    while !String::from_utf8_lossy(&answer).contains('}') {
        let read = tokio::time::timeout(wait, stream.read(&mut buffer)).await;
        let n = read
            .unwrap_or_else(|_| panic!("{path}: still reading after {sent} bytes"))
            .unwrap();
        assert!(n > 0, "{path}: no answer");
        answer.extend_from_slice(&buffer[..n]);
    }
    let answer = String::from_utf8(answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().to_string();
    (status, serde_json::from_str(body).unwrap())
}

#[tokio::test]
async fn nobody_makes_the_server_keep_a_huge_body_before_it_knows_them() {
    let s = start().await;
    for path in ["/api/login", "/api/setup", paths::PAIR] {
        let (status, body) = endless(&s, path, "", 64 * KIB).await;
        assert_eq!(status, "413", "{path}");
        assert_eq!(body["code"], "tooLarge", "{path}: {body}");
    }
    for path in ["/api/import", paths::REPORT, paths::VERSIONS] {
        let (status, _) = endless(&s, path, "x-spielstand-csrf: 1\r\n", 0).await;
        assert_eq!(status, "401", "{path}");
    }
}

#[tokio::test]
async fn a_known_caller_has_limits_that_fit_what_it_sends() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let report = |bytes: usize| {
        json!({ "stellwerkAgent": false, "laufzeit": false, "games": [{
            "game": "Hades", "location": "x".repeat(bytes), "prefix": null,
            "effectiveMode": "sync", "foreignSync": null, "problem": null }] })
    };
    let send = |bytes| {
        s.agent(&a, Method::POST, paths::REPORT)
            .json(&report(bytes))
            .send()
    };
    assert_eq!(send(5 * MIB).await.unwrap().status(), 200, "a large library");
    assert_eq!(send(17 * MIB).await.unwrap().status(), 413);

    let res = s
        .admin(Method::POST, "/api/import")
        .json(&json!({ "source": "x".repeat(3 * MIB) }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 413);
    assert_eq!(res.json::<Value>().await.unwrap()["code"], "tooLarge");
}

#[tokio::test]
async fn a_package_may_be_larger_than_any_other_body() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let noise: String = (0..600_000).map(|n: u32| sha256_hex(&n.to_be_bytes())).collect();
    let (meta, blob) = version(s.dir.path(), "Hades", &noise, None);
    assert!(meta.blob_size > 17 * MIB as u64);
    s.upload_ok(&a, &meta, &blob).await;
}

#[tokio::test]
async fn a_second_setup_is_refused_before_its_password_is_looked_at() {
    let s = start().await;
    let res = s
        .http
        .post(format!("{}/api/setup", s.url))
        .json(&json!({ "password": "short" }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 409);
}

/// The one thread for blocking work is taken, so a password can only be checked once it is free;
/// the thread that answers requests goes on meanwhile.
#[test]
fn passwords_are_checked_off_the_threads_that_answer() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let s = start().await;
        let (release, held) = std::sync::mpsc::channel::<()>();
        let blocker = tokio::task::spawn_blocking(move || held.recv());
        let login = s
            .http
            .post(format!("{}/api/login", s.url))
            .json(&json!({ "password": "correct horse" }))
            .send();
        tokio::pin!(login);
        let early = tokio::time::timeout(Duration::from_secs(3), &mut login).await;
        assert!(early.is_err(), "checked on the thread that answers requests");
        let health = s.http.get(format!("{}/healthz", s.url)).send();
        assert_eq!(health.await.unwrap().status(), 200);
        release.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        assert_eq!(login.await.unwrap().status(), 200);
    });
}

/// Someone who leaves or reloads the page while the password is checked did not guess: a right
/// password never counts, whether or not its answer still finds the browser.
#[test]
fn a_right_password_does_not_count_when_the_browser_left_meanwhile() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let s = start().await;
        let login = || {
            s.http
                .post(format!("{}/api/login", s.url))
                .json(&json!({ "password": "correct horse" }))
        };
        let (release, held) = std::sync::mpsc::channel::<()>();
        let blocker = tokio::task::spawn_blocking(move || held.recv());
        let left = (0..10).map(|_| login().timeout(Duration::from_secs(1)).send());
        for answer in futures::future::join_all(left).await {
            assert!(answer.unwrap_err().is_timeout());
        }
        release.send(()).unwrap();
        blocker.await.unwrap().unwrap();
        // One thread, in order: once this ran, the ten passwords before it are checked.
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        assert_eq!(login().send().await.unwrap().status(), 200);
    });
}

#[tokio::test]
async fn many_first_setups_at_once_are_slowed_down() {
    let s = start().await;
    sqlx::query("DELETE FROM admin")
        .execute(&s.state.db)
        .await
        .unwrap();
    let setups = (0..30).map(|_| {
        s.http
            .post(format!("{}/api/setup", s.url))
            .json(&json!({ "password": "correct horse" }))
            .send()
    });
    let statuses: Vec<u16> = futures::future::join_all(setups)
        .await
        .into_iter()
        .map(|res| res.unwrap().status().as_u16())
        .collect();
    let count = |status| statuses.iter().filter(|s| **s == status).count();
    assert_eq!(count(200), 1, "{statuses:?}");
    assert!(count(429) >= 1, "{statuses:?}");
}

/// Every address in 127.0.0.0/8 is this machine (on Linux).
#[cfg(target_os = "linux")]
#[tokio::test]
async fn one_that_guesses_does_not_lock_the_others_out() {
    let s = start().await;
    let login = async |from: &str, password: &str, forwarded: usize| {
        let http = reqwest::Client::builder()
            .local_address(from.parse::<std::net::IpAddr>().unwrap())
            .build()
            .unwrap();
        let req = http
            .post(format!("{}/api/login", s.url))
            .header("x-forwarded-for", format!("10.0.0.{forwarded}"))
            .json(&json!({ "password": password }));
        req.send().await.unwrap().status().as_u16()
    };
    let guesses = (0..15).map(|n| login("127.0.0.2", "a guess", n));
    let answers = futures::future::join_all(guesses).await;
    let refused = answers.iter().filter(|status| **status == 429).count();
    assert_eq!(refused, 5, "whatever address it claims to be: {answers:?}");
    assert_eq!(login("127.0.0.3", PASSWORD, 0).await, 200);
    assert_eq!(login("127.0.0.2", PASSWORD, 0).await, 429);
}
