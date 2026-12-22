//! "Keep both": one version with each side's changes, only when no file clashes, and only from
//! the state the chooser showed.

mod common;

use std::path::{Path, PathBuf};

use common::{TestAgent, TestServer, seen, start, version, version_files};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_core::pack;
use spielstand_protocol::{KnownResponse, UploadStatus, VersionMeta, paths};

const GAME: &str = "Stardew Valley";
const GAME_PATH: &str = "/api/games/Stardew%20Valley";
const SLOT1: &str = "<home>/.local/share/G/slot1.sav";
const SLOT2: &str = "<home>/.local/share/G/slot2.sav";

struct Conflict {
    ancestor: VersionMeta,
    head: VersionMeta,
    branch: VersionMeta,
}

/// The desktop plays slot 1, the deck offline slot 2 (or, with `clash`, slot 1 too).
async fn conflict(s: &TestServer, desktop: &TestAgent, deck: &TestAgent, clash: bool) -> Conflict {
    let work = s.dir.path();
    let base = [("slot1.sav", "farm"), ("slot2.sav", "mine"), ("index.dat", "i")];
    let (ancestor, blob) = version_files(work, GAME, &base, None, Some(600));
    s.upload_ok(desktop, &ancestor, &blob).await;
    let here = [
        ("slot1.sav", "farm, year 2"),
        ("slot2.sav", "mine"),
        ("index.dat", "i"),
    ];
    let (head, blob) = version_files(work, GAME, &here, Some(&ancestor.id), Some(1800));
    s.upload_ok(desktop, &head, &blob).await;
    let there = if clash {
        [
            ("slot1.sav", "farm, other year"),
            ("slot2.sav", "mine"),
            ("index.dat", "i"),
        ]
    } else {
        [
            ("slot1.sav", "farm"),
            ("slot2.sav", "mine, level 40"),
            ("index.dat", "i"),
        ]
    };
    let (branch, blob) = version_files(work, GAME, &there, Some(&ancestor.id), Some(900));
    assert_eq!(
        s.upload_ok(deck, &branch, &blob).await.status,
        UploadStatus::Branch
    );
    Conflict {
        ancestor,
        head,
        branch,
    }
}

async fn keep_both(s: &TestServer, seen: &Value) -> reqwest::Response {
    s.admin(Method::POST, &format!("{GAME_PATH}/keep-both"))
        .json(&json!({ "seen": seen }))
        .send()
        .await
        .unwrap()
}

/// The content of every file of version `id`, read from its stored package.
async fn contents(s: &TestServer, id: &str) -> Vec<(String, String)> {
    let meta = spielstand_server::versions::meta(&s.state.db, id)
        .await
        .unwrap()
        .unwrap();
    let blob = spielstand_server::blobs::path(&s.state.settings.blobs_dir(), &meta.blob_sha256);
    spielstand_core::pack::unpack(&blob, &meta.files)
        .unwrap()
        .into_iter()
        .map(|(path, bytes)| (path, String::from_utf8(bytes).unwrap()))
        .collect()
}

#[tokio::test]
async fn both_sides_changed_different_slots_and_both_are_kept() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let c = conflict(&s, &desktop, &deck, false).await;
    let shown = s.detail(GAME_PATH).await;
    assert_eq!(shown["conflictView"]["canKeepBoth"], true);

    let res = keep_both(&s, &seen(&shown)).await;
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    let after = s.detail(GAME_PATH).await;
    assert_eq!(after["openBranches"], json!([]));
    assert_eq!(after["conflict"], false);
    let head = after["head"].as_str().unwrap().to_string();
    let merged = spielstand_server::versions::meta(&s.state.db, &head)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(merged.parent.as_deref(), Some(c.head.id.as_str()));
    assert_eq!(merged.merged_from.as_deref(), Some(c.branch.id.as_str()));
    assert_eq!(
        contents(&s, &head).await,
        [
            ("<home>/.local/share/G/index.dat".to_string(), "i".to_string()),
            (SLOT1.to_string(), "farm, year 2".to_string()),
            (SLOT2.to_string(), "mine, level 40".to_string()),
        ]
    );
    // Nothing was replaced: both sides and their ancestor are still versions.
    let ids: Vec<&str> = after["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["meta"]["id"].as_str().unwrap())
        .collect();
    for kept in [&c.ancestor.id, &c.head.id, &c.branch.id] {
        assert!(ids.contains(&kept.as_str()));
    }
}

#[tokio::test]
async fn a_file_changed_on_both_sides_cannot_be_kept_twice() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let c = conflict(&s, &desktop, &deck, true).await;
    let shown = s.detail(GAME_PATH).await;
    assert_eq!(shown["conflictView"]["canKeepBoth"], false);
    assert_eq!(keep_both(&s, &seen(&shown)).await.status(), 400);
    let after = s.detail(GAME_PATH).await;
    assert_eq!(after["head"], c.head.id.as_str());
    assert_eq!(after["openBranches"], json!([c.branch.id]));
    assert_eq!(after["versions"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn keeping_both_of_what_was_shown_before_a_new_upload_is_refused() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let c = conflict(&s, &desktop, &deck, false).await;
    let shown = s.detail(GAME_PATH).await;
    let next = [
        ("slot1.sav", "farm, year 3"),
        ("slot2.sav", "mine"),
        ("index.dat", "i"),
    ];
    let (v3, blob) = version_files(s.dir.path(), GAME, &next, Some(&c.head.id), Some(60));
    s.upload_ok(&desktop, &v3, &blob).await;

    assert_eq!(keep_both(&s, &seen(&shown)).await.status(), 409);
    let after = s.detail(GAME_PATH).await;
    assert_eq!(after["head"], v3.id.as_str());
    assert_eq!(
        after["versions"].as_array().unwrap().len(),
        4,
        "no merged version stored"
    );
    let blobs = walk(&s.state.settings.blobs_dir());
    assert_eq!(blobs, 4, "and no package of one");
}

fn walk(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| if p.is_dir() { walk(&p) } else { 1 })
        .sum()
}

#[tokio::test]
async fn a_merged_state_descends_from_both_sides() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let c = conflict(&s, &desktop, &deck, false).await;
    keep_both(&s, &seen(&s.detail(GAME_PATH).await)).await;
    let merged = s.detail(GAME_PATH).await["head"].as_str().unwrap().to_string();
    let hash = spielstand_server::versions::meta(&s.state.db, &merged)
        .await
        .unwrap()
        .unwrap()
        .content_hash;
    // Another program copies the merged save to the deck: it is newer than the deck's state,
    // not an older one put over it.
    for (agent, base) in [(&deck, &c.branch.id), (&desktop, &c.head.id)] {
        let known: KnownResponse = s
            .agent(agent, Method::POST, paths::KNOWN)
            .json(&json!({ "game": GAME, "contentHash": hash, "base": base }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(known.version.as_deref(), Some(merged.as_str()));
        assert!(known.descends_from_base, "from {base}");
    }
}

#[tokio::test]
async fn a_device_cannot_claim_a_second_parent() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let c = conflict(&s, &desktop, &deck, false).await;
    let next = [("slot1.sav", "forged"), ("slot2.sav", "mine"), ("index.dat", "i")];
    let (mut forged, blob) = version_files(s.dir.path(), GAME, &next, Some(&c.head.id), None);
    forged.merged_from = Some(c.branch.id.clone());
    s.upload_ok(&desktop, &forged, &blob).await;
    let stored = spielstand_server::versions::meta(&s.state.db, &forged.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.merged_from, None);
}

#[tokio::test]
async fn a_side_that_played_on_meets_the_merged_state_at_its_own_last_state() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let c = conflict(&s, &desktop, &deck, false).await;
    keep_both(&s, &seen(&s.detail(GAME_PATH).await)).await;
    // The deck played on before it heard of the merge: its next state grew from its branch.
    let on = [
        ("slot1.sav", "farm"),
        ("slot2.sav", "mine, level 41"),
        ("index.dat", "i"),
    ];
    let (b2, blob) = version_files(s.dir.path(), GAME, &on, Some(&c.branch.id), Some(300));
    assert_eq!(s.upload_ok(&deck, &b2, &blob).await.status, UploadStatus::Branch);
    let view = &s.detail(GAME_PATH).await["conflictView"];
    assert_eq!(
        view["ancestor"]["id"],
        c.branch.id.as_str(),
        "found through the merge's second parent"
    );
    assert_eq!(view["sides"][1]["playedSeconds"], 300);
}

#[tokio::test]
async fn keeping_both_is_not_offered_when_no_save_file_would_be_left() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let work = s.dir.path();
    let (ancestor, blob) = version_files(work, GAME, &[("slot1.sav", "a"), ("slot2.sav", "b")], None, None);
    s.upload_ok(&desktop, &ancestor, &blob).await;
    // The desktop deleted slot 1, the deck slot 2: a merge would hold no file at all.
    let (head, blob) = version_files(work, GAME, &[("slot2.sav", "b")], Some(&ancestor.id), None);
    s.upload_ok(&desktop, &head, &blob).await;
    let (branch, blob) = version_files(work, GAME, &[("slot1.sav", "a")], Some(&ancestor.id), None);
    assert_eq!(
        s.upload_ok(&deck, &branch, &blob).await.status,
        UploadStatus::Branch
    );

    let shown = s.detail(GAME_PATH).await;
    assert_eq!(shown["conflictView"]["canKeepBoth"], false);
    assert_eq!(keep_both(&s, &seen(&shown)).await.status(), 400);
    assert_eq!(s.detail(GAME_PATH).await["head"], head.id.as_str());
}

/// A version with one file under each of these portable paths.
fn version_at(work: &Path, files: &[(&str, &str)], parent: Option<&str>) -> (VersionMeta, PathBuf) {
    let (mut meta, blob) = version(work, GAME, "replaced below", parent);
    let sources: Vec<pack::Source> = files
        .iter()
        .enumerate()
        .map(|(i, (portable, content))| {
            let path = work.join(format!("{}-{i}", meta.id));
            std::fs::write(&path, content).unwrap();
            pack::Source {
                portable: portable.to_string(),
                path,
            }
        })
        .collect();
    let packed = pack::pack(&sources, &blob).unwrap();
    meta.content_hash = packed.content_hash;
    meta.blob_sha256 = packed.blob_sha256;
    meta.blob_size = packed.blob_size;
    meta.files = packed.files;
    (meta, blob)
}

#[tokio::test]
async fn a_home_written_out_next_to_the_portable_one_does_not_get_in_the_way() {
    // The server leaves such a version as it is (`home_paths::rewritten`).
    let (out, own, other) = ("/home/tristan/.g/slot", "<home>/.g/slot", "<home>/.g/other");
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let work = s.dir.path();
    let (v1, blob) = version_at(work, &[(out, "old"), (own, "one"), (other, "o")], None);
    s.upload_ok(&desktop, &v1, &blob).await;
    let (v2, blob) = version_at(work, &[(out, "old"), (own, "one"), (other, "o2")], Some(&v1.id));
    s.upload_ok(&desktop, &v2, &blob).await;
    let (b1, blob) = version_at(work, &[(out, "old"), (own, "two"), (other, "o")], Some(&v1.id));
    s.upload_ok(&deck, &b1, &blob).await;

    let shown = s.detail(GAME_PATH).await;
    assert_eq!(shown["conflictView"]["canKeepBoth"], true);
    let res = keep_both(&s, &seen(&shown)).await;
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
}
