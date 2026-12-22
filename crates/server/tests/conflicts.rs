//! The web UI's answers to a conflict: they move the head only from the state the person saw.

mod common;

use common::{TestAgent, TestServer, seen, start, version, version_files};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_protocol::{PromoteOutcome, UploadStatus, paths};

const GAME: &str = "Elden Ring";
const GAME_PATH: &str = "/api/games/Elden%20Ring";

async fn detail(s: &TestServer) -> Value {
    s.detail(GAME_PATH).await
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

#[tokio::test]
async fn the_chooser_compares_both_sides_from_their_common_ancestor() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;
    let work = s.dir.path();
    let base = [("slot1.sav", "one"), ("slot2.sav", "two"), ("index.dat", "i")];
    let (v1, blob1) = version_files(work, GAME, &base, None, Some(600));
    s.upload_ok(&desktop, &v1, &blob1).await;
    // The desktop plays slot 1 twice (30 and 45 minutes), the deck offline slot 2 once (20).
    let (v2, blob2) = version_files(
        work,
        GAME,
        &[
            ("slot1.sav", "one more"),
            ("slot2.sav", "two"),
            ("index.dat", "i"),
        ],
        Some(&v1.id),
        Some(1800),
    );
    s.upload_ok(&desktop, &v2, &blob2).await;
    let (v3, blob3) = version_files(
        work,
        GAME,
        &[
            ("slot1.sav", "one more again"),
            ("slot2.sav", "two"),
            ("index.dat", "i"),
        ],
        Some(&v2.id),
        Some(2700),
    );
    s.upload_ok(&desktop, &v3, &blob3).await;
    let (b1, blob_b1) = version_files(
        work,
        GAME,
        &[
            ("slot1.sav", "one"),
            ("slot2.sav", "two on the deck"),
            ("index.dat", "i"),
        ],
        Some(&v1.id),
        Some(1200),
    );
    assert_eq!(
        s.upload_ok(&deck, &b1, &blob_b1).await.status,
        UploadStatus::Branch
    );

    let view = &detail(&s).await["conflictView"];
    assert_eq!(view["ancestor"]["id"], v1.id.as_str());
    assert_eq!(view["ancestor"]["deviceName"], "desktop");
    assert_eq!(view["sides"][0]["version"], v3.id.as_str(), "the head first");
    assert_eq!(view["sides"][0]["playedSeconds"], 4500);
    assert_eq!(view["sides"][0]["versionsSince"], 2);
    assert_eq!(view["sides"][1]["version"], b1.id.as_str());
    assert_eq!(view["sides"][1]["playedSeconds"], 1200);
    let files = view["files"].as_array().unwrap();
    assert_eq!(files.len(), 2, "the index is the same on every side: {files:?}");
    assert_eq!(files[0]["path"], "<home>/.local/share/G/slot1.sav");
    assert_eq!(files[0]["sides"][0]["change"], "changed");
    assert_eq!(files[0]["sides"][0]["size"], 14);
    assert_eq!(files[0]["sides"][1]["change"], "unchanged");
    assert_eq!(files[0]["ancestorSize"], 3);
    assert_eq!(files[1]["sides"][1]["change"], "changed");
    assert!(files.iter().all(|f| f["clash"] == false));
}

#[tokio::test]
async fn without_a_common_ancestor_the_sides_are_only_compared_with_each_other() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;
    let (v1, blob1) = version(s.dir.path(), GAME, "desktop", None);
    s.upload_ok(&desktop, &v1, &blob1).await;
    // The deck's first state: saves were there before it was paired.
    let (n1, blob_n1) = version(s.dir.path(), GAME, "deck", None);
    assert_eq!(
        s.upload_ok(&deck, &n1, &blob_n1).await.status,
        UploadStatus::Branch
    );

    let view = &detail(&s).await["conflictView"];
    assert!(view["ancestor"].is_null());
    assert!(view["sides"][0]["playedSeconds"].is_null());
    assert_eq!(view["files"][0]["sides"][0]["change"], Value::Null);
    assert_eq!(view["files"][0]["sidesAgree"], false);
    assert!(detail(&s).await["openBranches"].as_array().unwrap().len() == 1);
}

#[tokio::test]
async fn an_ancestor_in_the_trash_still_serves_as_the_reference() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let b = s.pair("deck").await;
    let (_, b1) = conflict(&s, &a, &b).await;
    let ancestor = detail(&s).await["conflictView"]["ancestor"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    sqlx::query("UPDATE versions SET deleted_at = '2026-01-01T00:00:00Z' WHERE id = ?")
        .bind(&ancestor)
        .execute(&s.state.db)
        .await
        .unwrap();
    let view = &detail(&s).await["conflictView"];
    assert_eq!(view["ancestor"]["id"], ancestor.as_str());

    // Removed for good: no reference any more, the sides are still compared.
    sqlx::query("DELETE FROM versions WHERE id = ?")
        .bind(&ancestor)
        .execute(&s.state.db)
        .await
        .unwrap();
    let view = &detail(&s).await["conflictView"];
    assert!(view["ancestor"].is_null());
    assert_eq!(view["sides"][1]["version"], b1.as_str());
    assert_eq!(view["files"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn playing_on_during_a_conflict_keeps_two_sides() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let b = s.pair("deck").await;
    let (_, b1) = conflict(&s, &a, &b).await;
    let shown = detail(&s).await;
    let (b2, blob) = version(s.dir.path(), GAME, "laptop, further", Some(&b1));
    assert_eq!(s.upload_ok(&b, &b2, &blob).await.status, UploadStatus::Branch);

    let now = detail(&s).await;
    assert_eq!(
        now["openBranches"],
        json!([b2.id]),
        "b2 is the same side, further on"
    );
    assert_eq!(now["conflictView"]["sides"][1]["versionsSince"], 2);
    assert!(
        now["versions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["meta"]["id"] == b1.as_str()),
        "b1 can still be loaded"
    );
    // Whoever still sees b1 is told that the state changed.
    assert_eq!(resolve(&s, &b1, &seen(&shown)).await.status(), 409);
}

/// The PC left a state for the one a person loaded there, and sends it only now.
#[tokio::test]
async fn a_state_set_aside_is_kept_and_changes_nothing() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let work = s.dir.path();
    let (v1, blob1) = version(work, GAME, "one", None);
    s.upload_ok(&a, &v1, &blob1).await;
    let (v2, blob2) = version(work, GAME, "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &blob2).await;
    // Grown from the current state, from an older one, and an older save put back.
    let mut put_back = version(work, GAME, "one", Some(&v2.id));
    put_back.0.trigger = spielstand_protocol::Trigger::BeforeRestore;
    let late = [
        version(work, GAME, "three", Some(&v2.id)),
        version(work, GAME, "other", Some(&v1.id)),
        put_back,
    ];
    for (meta, blob) in &late {
        let manifest = spielstand_protocol::UploadManifest {
            meta: meta.clone(),
            set_aside: true,
        };
        let mut body = spielstand_server::framing::encode_prefix(&serde_json::to_vec(&manifest).unwrap());
        body.extend(std::fs::read(blob).unwrap());
        let answer = s
            .agent(&a, Method::POST, paths::VERSIONS)
            .body(body)
            .send()
            .await
            .unwrap();
        let outcome: spielstand_protocol::UploadOutcome = answer.json().await.unwrap();
        assert_eq!(outcome.status, UploadStatus::Known);
        assert_eq!(outcome.head.as_deref(), Some(v2.id.as_str()));
    }
    let now = detail(&s).await;
    assert_eq!(now["head"], v2.id.as_str());
    assert_eq!(now["conflict"], false);
    assert_eq!(now["alerts"], json!([]));
    assert_eq!(now["versions"].as_array().unwrap().len(), 5);
    let (held,): (String,) = sqlx::query_as("SELECT version FROM device_bases")
        .fetch_one(&s.state.db)
        .await
        .unwrap();
    assert_eq!(held, v2.id, "what the PC holds it says itself");
}
