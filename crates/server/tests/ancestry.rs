//! What a version grew from stays known when retention removes versions, and saves the server had
//! before do not become the current state by themselves.

mod common;

use std::path::PathBuf;

use chrono::{Duration, Utc};
use common::*;
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_core::retention::Policy;
use spielstand_protocol::{KnownResponse, Trigger, UploadOutcome, UploadStatus, VersionMeta, paths};
use spielstand_server::{db, gc, versions};

const GAME: &str = "Hades";
const DETAIL: &str = "/api/games/Hades";

fn pack(s: &TestServer, content: &str, parent: Option<&str>, trigger: Trigger) -> (VersionMeta, PathBuf) {
    let (mut meta, blob) = version(s.dir.path(), GAME, content, parent);
    meta.trigger = trigger;
    (meta, blob)
}

async fn save(
    s: &TestServer,
    a: &TestAgent,
    content: &str,
    parent: Option<&str>,
    trigger: Trigger,
) -> (VersionMeta, UploadOutcome) {
    let (meta, blob) = pack(s, content, parent, trigger);
    let outcome = s.upload_ok(a, &meta, &blob).await;
    (meta, outcome)
}

/// `contents` played one after the other on `a`, each on the one before.
async fn chain(s: &TestServer, a: &TestAgent, contents: &[&str]) -> Vec<VersionMeta> {
    let mut played: Vec<VersionMeta> = vec![];
    for content in contents {
        let parent = played.last().map(|v| v.id.clone());
        played.push(save(s, a, content, parent.as_deref(), Trigger::Session).await.0);
    }
    played
}

async fn known(s: &TestServer, a: &TestAgent, hash: &str, base: &str) -> KnownResponse {
    s.agent(a, Method::POST, paths::KNOWN)
        .json(&json!({ "game": GAME, "contentHash": hash, "base": base }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn hold(s: &TestServer, a: &TestAgent, version: &str) {
    let res = s
        .agent(a, Method::POST, paths::BASES)
        .json(&json!({ "game": GAME, "version": version }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
}

async fn trash(s: &TestServer, id: &str, days: i64) {
    sqlx::query("UPDATE versions SET deleted_at = ? WHERE id = ?")
        .bind(db::ts(Utc::now() - Duration::days(days)))
        .bind(id)
        .execute(&s.state.db)
        .await
        .unwrap();
}

async fn purge(s: &TestServer, id: &str) {
    trash(s, id, gc::TRASH_DAYS + 1).await;
    assert_eq!(gc::purge(&s.state).await.unwrap(), 1);
}

async fn is_live(s: &TestServer, id: &str) -> bool {
    versions::meta(&s.state.db, id).await.unwrap().is_some()
}

async fn parent_of(s: &TestServer, id: &str) -> Option<String> {
    versions::meta(&s.state.db, id).await.unwrap().unwrap().parent
}

fn alerts(detail: &Value) -> Vec<(&str, &str)> {
    let alerts = detail["alerts"].as_array().unwrap();
    alerts
        .iter()
        .map(|a| {
            (
                a["lostVersion"].as_str().unwrap(),
                a["foundVersion"].as_str().unwrap(),
            )
        })
        .collect()
}

#[tokio::test]
async fn an_older_save_is_recognised_in_the_trash_and_comes_out_of_it() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    trash(&s, &v[0].id, 1).await;
    let found = known(&s, &a, &v[0].content_hash, &v[2].id).await;
    assert_eq!(found.version.as_deref(), Some(v[0].id.as_str()));
    assert!(!found.descends_from_base);
    assert!(is_live(&s, &v[0].id).await, "the PC holds it now");
}

#[tokio::test]
async fn a_version_removed_for_good_still_connects_its_neighbours() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["one", "two", "three", "four"]).await;
    purge(&s, &v[1].id).await;
    purge(&s, &v[2].id).await;
    let newer = known(&s, &a, &v[3].content_hash, &v[0].id).await;
    assert_eq!(newer.version.as_deref(), Some(v[3].id.as_str()));
    assert!(newer.descends_from_base, "four still grew from one");
    // The saves of a removed version are not on the server: the PC has to upload them.
    let removed = known(&s, &a, &v[1].content_hash, &v[0].id).await;
    assert_eq!(removed.version, None);
}

#[tokio::test]
async fn an_alert_settles_across_a_removed_version() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one", "two", "three", "four"]).await;
    let report = json!({ "game": GAME, "lost": v[1].id, "found": v[0].id });
    let res = s
        .agent(&deck, Method::POST, paths::OVERWRITES)
        .json(&report)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    purge(&s, &v[2].id).await;
    hold(&s, &deck, &v[3].id).await;
    assert_eq!(alerts(&s.detail(DETAIL).await), []);
}

/// The page lacks the versions that are gone, so the server says what builds on what.
#[tokio::test]
async fn an_alert_says_that_the_current_state_grew_from_the_lost_one_across_a_removed_version() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one", "two", "three", "four"]).await;
    let report = json!({ "game": GAME, "lost": v[1].id, "found": v[0].id });
    let sent = s
        .agent(&deck, Method::POST, paths::OVERWRITES)
        .json(&report)
        .send()
        .await
        .unwrap();
    assert!(sent.status().is_success());
    let built_on = || async {
        let alert = s.detail(DETAIL).await["alerts"][0].clone();
        (
            alert["headBuildsOnLost"] == true,
            alert["lostBuildsOnHead"] == true,
        )
    };
    assert_eq!(built_on().await, (true, false));
    purge(&s, &v[2].id).await;
    assert_eq!(built_on().await, (true, false));
    sqlx::query("UPDATE games SET head = ?")
        .bind(&v[0].id)
        .execute(&s.state.db)
        .await
        .unwrap();
    assert_eq!(built_on().await, (false, true));
}

#[tokio::test]
async fn an_older_save_uploaded_without_asking_is_kept_but_does_not_become_the_current_state() {
    let s = start().await;
    let a = s.pair("desktop").await;
    for removed in [false, true] {
        let first = format!("one {removed}");
        let head = s.detail(DETAIL).await["head"].as_str().map(str::to_string);
        let (v1, _) = save(&s, &a, &first, head.as_deref(), Trigger::Session).await;
        let (v2, _) = save(&s, &a, "two", Some(&v1.id), Trigger::Session).await;
        let (v3, _) = save(
            &s,
            &a,
            &format!("three {removed}"),
            Some(&v2.id),
            Trigger::Session,
        )
        .await;
        if removed {
            purge(&s, &v1.id).await;
        }
        let (back, blob) = pack(&s, &first, Some(&v3.id), Trigger::CatchUp);
        let outcome = s.upload_ok(&a, &back, &blob).await;
        assert_eq!(outcome.status, UploadStatus::Known);
        assert_eq!(outcome.head.as_deref(), Some(v3.id.as_str()));
        let detail = s.detail(DETAIL).await;
        assert_eq!(detail["head"], v3.id);
        assert_eq!(detail["conflict"], false);
        assert!(is_live(&s, &back.id).await);
        assert!(alerts(&detail).contains(&(&v3.id, &back.id)), "{detail}");
        // It is the old state again, not one that grew from the newest.
        assert_eq!(parent_of(&s, &back.id).await.as_deref(), Some(v1.id.as_str()));
        assert!(!known(&s, &a, &back.content_hash, &v3.id).await.descends_from_base);
        // Sent twice (the answer got lost), nothing changes.
        s.upload_ok(&a, &back, &blob).await;
        assert_eq!(alerts(&s.detail(DETAIL).await).len(), alerts(&detail).len());

        hold(&s, &a, &v3.id).await;
        assert_eq!(
            alerts(&s.detail(DETAIL).await),
            [],
            "the PC caught up with the current state"
        );
    }
}

#[tokio::test]
async fn playing_on_from_an_older_save_is_a_second_state_measured_from_it() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    let (back, _) = save(&s, &a, "one", Some(&v[2].id), Trigger::CatchUp).await;
    let (played, outcome) = save(&s, &a, "other two", Some(&back.id), Trigger::Session).await;
    assert_eq!(outcome.status, UploadStatus::Branch);
    let detail = s.detail(DETAIL).await;
    assert_eq!(detail["head"], v[2].id);
    assert_eq!(detail["openBranches"], json!([played.id]));
    assert_eq!(detail["conflictView"]["ancestor"]["id"], v[0].id);
}

#[tokio::test]
async fn a_new_game_with_the_same_first_save_is_the_current_state() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["start", "two", "three"]).await;
    for trigger in [Trigger::Session, Trigger::Interim] {
        let head = s.detail(DETAIL).await["head"].as_str().unwrap().to_string();
        let (played, _) = save(&s, &a, "far", Some(&head), Trigger::Session).await;
        let (new_game, outcome) = save(&s, &a, "start", Some(&played.id), trigger).await;
        assert_eq!(outcome.status, UploadStatus::Head, "{trigger:?}");
        let detail = s.detail(DETAIL).await;
        assert_eq!(detail["head"], new_game.id);
        assert_eq!(alerts(&detail), []);
        assert_eq!(
            parent_of(&s, &new_game.id).await.as_deref(),
            Some(played.id.as_str())
        );
    }
    assert!(is_live(&s, &v[2].id).await);
}

#[tokio::test]
async fn an_older_state_loaded_by_hand_is_the_one_to_continue_from() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    hold(&s, &deck, &v[2].id).await;
    let seen = serde_json::from_value(seen(&s.detail(DETAIL).await)).unwrap();
    versions::continue_from(&s.state, GAME, &v[0].id, &seen)
        .await
        .unwrap();

    // The deck was offline and got the same files another way: it has the current state.
    let (_, outcome) = save(&s, &deck, "one", Some(&v[2].id), Trigger::CatchUp).await;
    assert_eq!(outcome.status, UploadStatus::Known);
    assert_eq!(alerts(&s.detail(DETAIL).await), []);

    let (played, outcome) = save(&s, &a, "another two", Some(&v[0].id), Trigger::Session).await;
    assert_eq!(outcome.status, UploadStatus::Head);
    // The state left behind comes back by itself: it is no step forward from here either.
    let (_, outcome) = save(&s, &a, "three", Some(&played.id), Trigger::CatchUp).await;
    assert_eq!(outcome.status, UploadStatus::Known);
    assert_eq!(s.detail(DETAIL).await["head"], played.id);
}

#[tokio::test]
async fn a_newer_save_copied_offline_is_no_second_state() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    let (copied, outcome) = save(&s, &deck, "two", Some(&v[0].id), Trigger::CatchUp).await;
    assert_eq!(outcome.status, UploadStatus::Known);
    let detail = s.detail(DETAIL).await;
    assert_eq!(detail["head"], v[2].id);
    assert_eq!(detail["conflict"], false);
    assert_eq!(alerts(&detail), [], "the deck moved forward");
    assert_eq!(parent_of(&s, &copied.id).await.as_deref(), Some(v[1].id.as_str()));
}

#[tokio::test]
async fn a_pc_whose_version_was_removed_goes_on_by_its_saves() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one"]).await;
    // The deck's own version of the same saves; what the server protects is the current state.
    let (same, outcome) = save(&s, &deck, "one", None, Trigger::Session).await;
    assert_eq!(outcome.status, UploadStatus::Known);
    purge(&s, &same.id).await;
    let (_, outcome) = save(&s, &deck, "two", Some(&same.id), Trigger::Session).await;
    assert_eq!(outcome.status, UploadStatus::Head);
    assert!(is_live(&s, &v[0].id).await);
}

#[tokio::test]
async fn what_a_pc_holds_or_a_game_continues_from_leaves_the_trash_and_is_not_removed() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    // The version went to the trash between the answer to the PC and its report.
    trash(&s, &v[0].id, 1).await;
    hold(&s, &deck, &v[0].id).await;
    assert!(is_live(&s, &v[0].id).await);
    // However it got there: the purge looks again.
    for id in [&v[0].id, &v[2].id] {
        trash(&s, id, gc::TRASH_DAYS + 1).await;
    }
    assert_eq!(gc::purge(&s.state).await.unwrap(), 0);
}

#[tokio::test]
async fn a_pc_can_still_fetch_a_version_that_just_went_to_the_trash() {
    // It works through its games with the heads it asked for up to a minute ago.
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["one", "two"]).await;
    trash(&s, &v[0].id, 1).await;
    for path in [
        format!("{}/{}/meta", paths::VERSIONS, v[0].id),
        paths::version_blob(&v[0].id),
    ] {
        let res = s.agent(&a, Method::GET, &path).send().await.unwrap();
        assert_eq!(res.status(), 200, "{path}");
    }
}

#[tokio::test]
async fn a_version_is_not_stored_without_its_package() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let (mut meta, _) = pack(&s, "one", None, Trigger::Session);
    meta.device = a.device_id.clone();
    let id = meta.id.clone();
    let version = versions::NewVersion {
        meta,
        pinned: false,
        label: None,
    };
    // As when the package of the same saves was removed after the upload found it in place.
    assert!(versions::insert_external(&s.state, version, false).await.is_err());
    assert!(!is_live(&s, &id).await);
}

#[tokio::test]
async fn what_an_open_alert_offers_to_put_back_is_not_removed() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    trash(&s, &v[1].id, 1).await;
    let report = json!({ "game": GAME, "lost": v[1].id, "found": v[0].id });
    let res = s
        .agent(&a, Method::POST, paths::OVERWRITES)
        .json(&report)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    assert!(is_live(&s, &v[1].id).await, "it came out of the trash for it");
    trash(&s, &v[1].id, gc::TRASH_DAYS + 1).await;
    assert_eq!(gc::purge(&s.state).await.unwrap(), 0);
}

#[tokio::test]
async fn a_removed_version_sent_again_does_not_descend_from_itself() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    let (again, blob) = pack(&s, "one", Some(&v[2].id), Trigger::CatchUp);
    s.upload_ok(&a, &again, &blob).await;
    let (last, _) = save(&s, &a, "one", Some(&v[2].id), Trigger::CatchUp).await;
    let last_parent = parent_of(&s, &last.id).await;
    assert_eq!(last_parent.as_deref(), Some(v[0].id.as_str()));
    sqlx::query("UPDATE versions SET parent = ? WHERE id = ?")
        .bind(&again.id)
        .bind(&last.id)
        .execute(&s.state.db)
        .await
        .unwrap();
    purge(&s, &again.id).await;
    s.upload_ok(&a, &again, &blob).await;
    let mut db = s.state.db.acquire().await.unwrap();
    let up = spielstand_server::known::ancestors(&mut db, &again.id)
        .await
        .unwrap();
    assert_eq!(up, [v[0].id.clone()]);
}

/// The deck was away while the desktop played on for months, and retention thinned that out.
#[tokio::test]
async fn the_play_time_of_a_side_counts_removed_versions_too() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one", "two", "three", "four"]).await;
    hold(&s, &deck, &v[0].id).await;
    save(&s, &deck, "other two", Some(&v[0].id), Trigger::Session).await;
    let before = s.detail(DETAIL).await["conflictView"]["sides"].clone();
    assert_eq!(before[0]["playedSeconds"], 180);
    purge(&s, &v[1].id).await;
    purge(&s, &v[2].id).await;
    assert_eq!(s.detail(DETAIL).await["conflictView"]["sides"], before);
}

/// The PC's report of what it holds got lost, so the server did not know that it needs `lost`.
#[tokio::test]
async fn an_overwritten_state_in_the_trash_is_reported_and_comes_out_of_it() {
    let s = start().await;
    let (a, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let v = chain(&s, &a, &["one", "two", "three"]).await;
    trash(&s, &v[1].id, 1).await;
    let report = json!({ "game": GAME, "lost": v[1].id, "found": v[0].id });
    let res = s
        .agent(&deck, Method::POST, paths::OVERWRITES)
        .json(&report)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(
        alerts(&s.detail(DETAIL).await),
        [(v[1].id.as_str(), v[0].id.as_str())]
    );
    assert!(is_live(&s, &v[1].id).await, "the alert offers to load it");
}

/// Servers before did not protect the state an open alert offers: it can be in the trash of their
/// database, where it is neither shown nor ever removed.
#[tokio::test]
async fn what_is_in_use_but_in_the_trash_comes_out_of_it() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = chain(&s, &a, &["one", "two", "three", "four"]).await;
    let report = json!({ "game": GAME, "lost": v[1].id, "found": v[0].id });
    let res = s
        .agent(&a, Method::POST, paths::OVERWRITES)
        .json(&report)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    for old in &v[..3] {
        trash(&s, &old.id, gc::TRASH_DAYS - 1).await;
    }
    gc::trash_expired(&s.state, Policy::default()).await.unwrap();
    assert!(is_live(&s, &v[1].id).await, "the alert offers to load it");
    assert!(!is_live(&s, &v[2].id).await, "nothing needs it");
}
