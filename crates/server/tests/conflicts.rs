//! The web UI's answers to a conflict: they move the head only from the state the person saw.

mod common;

use common::{TestAgent, TestServer, start, version};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_protocol::{PromoteOutcome, UploadStatus, paths};

const GAME: &str = "Elden Ring";
const GAME_PATH: &str = "/api/games/Elden%20Ring";

async fn detail(s: &TestServer) -> Value {
    s.admin(Method::GET, GAME_PATH)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

/// What the chooser showed: the head and the open branches, as the web UI sends them back.
fn seen(detail: &Value) -> Value {
    json!({ "head": detail["head"], "openBranches": detail["openBranches"] })
}

async fn resolve(s: &TestServer, version: &str, seen: &Value) -> reqwest::Response {
    s.admin(Method::POST, &format!("{GAME_PATH}/resolve"))
        .json(&json!({ "version": version, "seen": seen }))
        .send()
        .await
        .unwrap()
}

/// `a` uploads v1 and v2, `b` a branch on v1: one conflict between v2 and b1.
async fn conflict(s: &TestServer, a: &TestAgent, b: &TestAgent) -> (String, String) {
    let work = s.dir.path();
    let (v1, blob1) = version(work, GAME, "one", None);
    s.upload_ok(a, &v1, &blob1).await;
    let (v2, blob2) = version(work, GAME, "two", Some(&v1.id));
    s.upload_ok(a, &v2, &blob2).await;
    let (b1, blob_b1) = version(work, GAME, "laptop", Some(&v1.id));
    assert_eq!(s.upload_ok(b, &b1, &blob_b1).await.status, UploadStatus::Branch);
    (v2.id, b1.id)
}

#[tokio::test]
async fn a_choice_made_on_a_head_that_moved_meanwhile_is_refused() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let b = s.pair("deck").await;
    let (v2, b1) = conflict(&s, &a, &b).await;
    let shown = detail(&s).await;

    // While the chooser is open, the desktop plays on and uploads v3 on top of v2.
    let (v3, blob3) = version(s.dir.path(), GAME, "three", Some(&v2));
    assert_eq!(s.upload_ok(&a, &v3, &blob3).await.status, UploadStatus::Head);

    let res = resolve(&s, &b1, &seen(&shown)).await;
    assert_eq!(res.status(), 409, "v3 must not be superseded unseen");
    let now = detail(&s).await;
    assert_eq!(now["head"], v3.id.as_str());
    assert_eq!(now["openBranches"], json!([b1]), "the conflict stays open");

    // Seen again, the same choice goes through.
    assert!(resolve(&s, &b1, &seen(&now)).await.status().is_success());
    let after = detail(&s).await;
    assert_eq!(after["head"], b1.as_str());
    assert_eq!(after["openBranches"], json!([]));
}

#[tokio::test]
async fn a_choice_made_before_another_branch_arrived_is_refused() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let b = s.pair("deck").await;
    let c = s.pair("laptop").await;
    let (v2, b1) = conflict(&s, &a, &b).await;
    let shown = detail(&s).await;

    // A third PC played offline too; its state arrives while the chooser is open.
    let (c1, blob_c1) = version(s.dir.path(), GAME, "third", Some(&b1));
    assert_eq!(s.upload_ok(&c, &c1, &blob_c1).await.status, UploadStatus::Branch);

    // Choosing the head would close c1's conflict too, without anyone having seen it.
    assert_eq!(resolve(&s, &v2, &seen(&shown)).await.status(), 409);
    let now = detail(&s).await;
    let mut open: Vec<String> = serde_json::from_value(now["openBranches"].clone()).unwrap();
    open.sort();
    let mut expected = vec![b1.clone(), c1.id.clone()];
    expected.sort();
    assert_eq!(open, expected);
}

#[tokio::test]
async fn only_a_shown_choice_can_be_chosen() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let b = s.pair("deck").await;
    let (_, _) = conflict(&s, &a, &b).await;
    let shown = detail(&s).await;
    let v1 = shown["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["meta"]["parent"].is_null())
        .unwrap()["meta"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(resolve(&s, &v1, &seen(&shown)).await.status(), 400);
}

#[tokio::test]
async fn keep_mine_on_a_pc_leaves_the_other_pcs_conflicts_open() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let b = s.pair("deck").await;
    let c = s.pair("laptop").await;
    let (v2, b1) = conflict(&s, &a, &b).await;
    let (v3, blob3) = version(s.dir.path(), GAME, "three", Some(&v2));
    s.upload_ok(&a, &v3, &blob3).await;
    let (c2, blob_c2) = version(s.dir.path(), GAME, "laptop offline", Some(&v2));
    assert_eq!(s.upload_ok(&c, &c2, &blob_c2).await.status, UploadStatus::Branch);

    let head = detail(&s).await["head"].as_str().unwrap().to_string();
    let promoted: PromoteOutcome = s
        .agent(&b, Method::POST, &paths::version_promote(&b1))
        .json(&json!({ "expectedHead": head }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(promoted.promoted);
    // The deck chose for itself; the laptop's state was not part of that question.
    assert_eq!(detail(&s).await["openBranches"], json!([c2.id]));
}
