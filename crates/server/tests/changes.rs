//! An open page hears of a change within moments, whoever made it, and nothing while all is quiet.

mod common;

use std::time::Duration;

use common::{TestServer, start, version};
use reqwest::Method;

/// Reads the server's messages on one open page.
struct Page(reqwest::Response);

impl Page {
    async fn open(s: &TestServer) -> Self {
        let res = s.admin(Method::GET, "/api/changes").send().await.unwrap();
        assert_eq!(res.headers()["content-type"], "text/event-stream");
        assert!(!res.headers().contains_key("content-encoding"));
        Self(res)
    }

    /// The next message, or `None` when none comes for a while.
    async fn next(&mut self) -> Option<String> {
        let chunk = tokio::time::timeout(Duration::from_secs(4), self.0.chunk()).await;
        let chunk = chunk.ok()?.unwrap().expect("the line stays open");
        Some(String::from_utf8(chunk.to_vec()).unwrap())
    }
}

const CHANGED: Option<&str> = Some("data: changed\n\n");

#[tokio::test]
async fn an_open_page_hears_of_changes_and_only_of_them() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let mut page = Page::open(&s).await;
    assert_eq!(page.next().await.as_deref(), CHANGED, "the line works");
    assert_eq!(page.next().await, None);

    let (v1, blob) = version(s.dir.path(), "Hades", "one", None);
    s.upload_ok(&a, &v1, &blob).await;
    assert_eq!(page.next().await.as_deref(), CHANGED, "a version");

    // Not in the database: who is connected.
    let (id, _rx) = s.state.hub.connect(&a.device_id);
    while page.next().await.is_some() {}
    s.state.hub.disconnect(&a.device_id, id);
    assert_eq!(page.next().await.as_deref(), CHANGED, "a PC that left");

    let cover = (1_145_360, "1145360.jpg".to_string());
    s.state.covers.write().unwrap().files.extend([cover]);
    assert_eq!(page.next().await.as_deref(), CHANGED, "a cover that arrived");
}

#[tokio::test]
async fn it_needs_a_login() {
    let s = start().await;
    let res = reqwest::get(format!("{}/api/changes", s.url)).await.unwrap();
    assert_eq!(res.status(), 401);
}
