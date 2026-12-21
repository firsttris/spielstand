//! Versions a Bazzite PC stored with `/var/home/<user>/…` get `<home>/…` once, without touching
//! their packages; the conflict they caused shows no file that differs.

mod common;

use std::path::{Path, PathBuf};

use chrono::Utc;
use common::*;
use reqwest::Method;
use spielstand_core::pack::{self, Source};
use spielstand_protocol::{FileEntry, KnownResponse, Trigger, VersionMeta, paths};
use spielstand_server::home_paths;

const GAME: &str = "Broken Sword 5: The Serpent's Curse";
const SAVES: [(&str, &str); 3] = [
    ("BS5Save_0.000", "slot 0"),
    ("BS5Save_0.001", "slot 1"),
    ("vt7.ini", "[video]"),
];

/// The saves packed under `home` (`<home>` or a written-out home).
fn bs5(dir: &Path, home: &str, prefix: Option<&str>) -> (VersionMeta, PathBuf) {
    let id = spielstand_core::new_version_id(Utc::now());
    let work = dir.join(&id);
    std::fs::create_dir_all(&work).unwrap();
    let sources: Vec<Source> = SAVES
        .iter()
        .map(|(name, content)| {
            let path = work.join(name);
            std::fs::write(&path, content).unwrap();
            Source {
                portable: format!("{home}/.bs5/{name}"),
                path,
            }
        })
        .collect();
    let blob = dir.join(format!("{id}.tar.zst"));
    let packed = pack::pack(&sources, &blob).unwrap();
    let meta = VersionMeta {
        id,
        game: GAME.into(),
        parent: None,
        device: String::new(),
        created_at: Utc::now(),
        trigger: Trigger::CatchUp,
        session_seconds: None,
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: prefix.map(str::to_string),
        title: None,
        merged_from: None,
    };
    (meta, blob)
}

async fn report(s: &TestServer, device: &str, location: &str) {
    let report = serde_json::json!({ "games": [{ "game": GAME, "location": location, "prefix": null }] });
    sqlx::query("UPDATE devices SET report = ? WHERE id = ?")
        .bind(report.to_string())
        .bind(device)
        .execute(&s.state.db)
        .await
        .unwrap();
}

async fn stored(s: &TestServer, id: &str) -> (Vec<FileEntry>, String, String, Option<String>) {
    let (files, content_hash, blob, prefix): (String, String, String, Option<String>) =
        sqlx::query_as("SELECT files_json, content_hash, blob_sha256, prefix FROM versions WHERE id = ?")
            .bind(id)
            .fetch_one(&s.state.db)
            .await
            .unwrap();
    (serde_json::from_str(&files).unwrap(), content_hash, blob, prefix)
}

#[tokio::test]
async fn a_written_out_home_becomes_home_once_and_the_package_still_opens() {
    let s = start().await;
    let (deck, bazzite, other) = (
        s.pair("steamdeck").await,
        s.pair("bazzite").await,
        s.pair("unreported").await,
    );
    report(&s, &deck.device_id, "/home/deck/.bs5").await;
    report(&s, &bazzite.device_id, "/var/home/tristan/.bs5").await;
    let dir = s.dir.path();

    let (head, head_blob) = bs5(dir, "<home>", None);
    s.upload_ok(&deck, &head, &head_blob).await;
    let (branch, branch_blob) = bs5(dir, "/var/home/tristan", Some("/home/tristan/Games/BS5/prefix"));
    s.upload_ok(&bazzite, &branch, &branch_blob).await;
    let (unreported, unreported_blob) = bs5(dir, "/var/home/tristan", None);
    let unreported = VersionMeta {
        game: "Other".into(),
        ..unreported
    };
    s.upload_ok(&other, &unreported, &unreported_blob).await;
    assert_ne!(branch.content_hash, head.content_hash, "the paths differ");

    assert_eq!(home_paths::normalize(&s.state.db).await.unwrap(), 1);

    let (files, content_hash, blob, prefix) = stored(&s, &branch.id).await;
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "<home>/.bs5/BS5Save_0.000",
            "<home>/.bs5/BS5Save_0.001",
            "<home>/.bs5/vt7.ini"
        ]
    );
    assert_eq!(
        content_hash, head.content_hash,
        "the same files, the same content hash"
    );
    assert_eq!(content_hash, pack::content_hash(&files));
    assert_eq!(blob, branch.blob_sha256, "the package is not touched");
    assert!(
        files
            .iter()
            .zip(&branch.files)
            .all(|(new, old)| new.sha256 == old.sha256 && new.size == old.size)
    );
    assert_eq!(prefix.as_deref(), Some("<home>/Games/BS5/prefix"));
    let stored_blob = spielstand_server::blobs::path(&s.state.settings.blobs_dir(), &blob);
    let contents = pack::unpack(&stored_blob, &files).unwrap();
    assert_eq!(contents["<home>/.bs5/vt7.ini"], b"[video]");

    assert_eq!(
        stored(&s, &unreported.id).await.0,
        unreported.files,
        "no report, no home known"
    );
    assert_eq!(stored(&s, &head.id).await.0, head.files);

    assert_eq!(
        home_paths::normalize(&s.state.db).await.unwrap(),
        0,
        "a second run does nothing"
    );

    let detail = s.detail(&format!("/api/games/{}", urlencode(GAME))).await;
    assert_eq!(
        detail["openBranches"],
        serde_json::json!([branch.id]),
        "the branch is still open"
    );
    assert_eq!(
        detail["conflictView"]["files"],
        serde_json::json!([]),
        "no file differs"
    );
}

#[tokio::test]
async fn a_rewritten_base_is_known_as_itself_when_a_newer_version_has_the_same_files() {
    // The Bazzite PC stored its saves first; the Deck stored the same files later, unrelated.
    // After the rewrite both have one content hash. The Bazzite disk still holds its base: the
    // server must name that base, not the Deck's version as "not descending from the base",
    // which the agent reports as saves another tool overwrote.
    let s = start().await;
    let (deck, bazzite) = (s.pair("steamdeck").await, s.pair("bazzite").await);
    report(&s, &bazzite.device_id, "/var/home/tristan/.bs5").await;
    let dir = s.dir.path();
    let (base, base_blob) = bs5(dir, "/var/home/tristan", None);
    s.upload_ok(&bazzite, &base, &base_blob).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let (newer, newer_blob) = bs5(dir, "<home>", None);
    s.upload_ok(&deck, &newer, &newer_blob).await;
    assert_eq!(home_paths::normalize(&s.state.db).await.unwrap(), 1);

    let known: KnownResponse = s
        .agent(&bazzite, Method::POST, paths::KNOWN)
        .json(&serde_json::json!({ "game": GAME, "contentHash": newer.content_hash, "base": base.id }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(known.version.as_deref(), Some(base.id.as_str()));
    assert!(known.descends_from_base, "nothing was lost");
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}
