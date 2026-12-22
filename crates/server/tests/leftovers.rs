//! Packages without a version and temporary files are cleared away, and never a package that has
//! or is about to get a version.

mod common;

use std::path::PathBuf;

use chrono::{Duration, Utc};
use common::{TestServer, start, version};
use spielstand_protocol::{UploadStatus, VersionMeta};
use spielstand_server::{
    blobs, db, gc, known,
    leftovers::{claim, sweep},
    mirror,
    versions::{self, NewVersion},
};

/// A package in the store whose version was never stored.
async fn unused(s: &TestServer, content: &str) -> (VersionMeta, PathBuf) {
    let (meta, blob) = version(s.dir.path(), "G", content, None);
    blobs::store_file(&s.state.settings.blobs_dir(), &blob, &meta.blob_sha256)
        .await
        .unwrap();
    (meta, blob)
}

fn has(s: &TestServer, meta: &VersionMeta) -> bool {
    blobs::path(&s.state.settings.blobs_dir(), &meta.blob_sha256).exists()
}

async fn sweep_in(s: &TestServer, days: i64) -> usize {
    sweep(&s.state, Utc::now() + Duration::days(days)).await.unwrap()
}

#[tokio::test]
async fn a_package_no_version_names_goes_after_thirty_days() {
    let s = start().await;
    let (meta, _) = unused(&s, "never stored").await;
    assert_eq!(sweep_in(&s, 0).await, 0);
    assert_eq!(sweep_in(&s, 29).await, 0);
    assert!(has(&s, &meta));
    assert_eq!(sweep_in(&s, 31).await, 1);
    assert!(!has(&s, &meta));
}

#[tokio::test]
async fn a_package_found_unused_for_the_first_time_stays_however_old_it_is() {
    let s = start().await;
    let (meta, _) = unused(&s, "the database is an older copy").await;
    assert_eq!(sweep_in(&s, 400).await, 0);
    assert!(has(&s, &meta));
}

#[tokio::test]
async fn the_packages_of_versions_stay_also_in_the_trash() {
    let s = start().await;
    let a = s.pair("pc").await;
    let (v1, blob1) = version(s.dir.path(), "G", "one", None);
    s.upload_ok(&a, &v1, &blob1).await;
    let (v2, blob2) = version(s.dir.path(), "G", "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &blob2).await;
    sqlx::query("UPDATE versions SET deleted_at = ? WHERE id = ?")
        .bind(db::now())
        .bind(&v1.id)
        .execute(&s.state.db)
        .await
        .unwrap();
    for days in [0, 31, 62] {
        assert_eq!(sweep_in(&s, days).await, 0);
    }
    assert!(has(&s, &v1) && has(&s, &v2));
}

#[tokio::test]
async fn a_long_unused_package_that_is_being_stored_again_stays() {
    let s = start().await;
    let (meta, _) = unused(&s, "again").await;
    sweep_in(&s, -40).await;
    // The upload has claimed the package and found it in the store, its version is not there yet.
    claim(&s.state.db, &meta.blob_sha256).await.unwrap();
    assert_eq!(sweep_in(&s, 0).await, 0);
    assert!(has(&s, &meta));
}

async fn noted_as_unused(s: &TestServer) -> i64 {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM unused_packages")
        .fetch_one(&s.state.db)
        .await
        .unwrap();
    n
}

#[tokio::test]
async fn an_upload_and_a_restore_claim_the_package_they_store() {
    let mirror = tempfile::tempdir().unwrap();
    let remote = mirror::LocalDir(mirror.path().into());
    let s = start().await;
    let a = s.pair("pc").await;
    let (meta, blob) = unused(&s, "one").await;
    sweep_in(&s, -40).await;
    assert_eq!(noted_as_unused(&s).await, 1);
    s.upload_ok(&a, &meta, &blob).await;
    assert_eq!(noted_as_unused(&s).await, 0);
    mirror::sync_once(&s.state, &remote).await.unwrap();

    let fresh = start().await;
    let blobs_dir = fresh.state.settings.blobs_dir();
    blobs::store_file(&blobs_dir, &blob, &meta.blob_sha256)
        .await
        .unwrap();
    sweep_in(&fresh, -40).await;
    assert_eq!(noted_as_unused(&fresh).await, 1);
    mirror::restore(&fresh.state, &remote).await.unwrap();
    assert_eq!(noted_as_unused(&fresh).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn uploads_of_long_unused_packages_and_the_sweep_at_once() {
    let s = start().await;
    let a = s.pair("pc").await;
    let mut all = vec![];
    for i in 0..60 {
        all.push(unused(&s, &format!("state {i}")).await);
    }
    sweep_in(&s, -40).await;
    let state = s.state.clone();
    let sweeping = tokio::spawn(async move { sweep(&state, Utc::now()).await.unwrap() });
    for (meta, blob) in &all {
        let outcome = s.upload_ok(&a, meta, blob).await;
        assert!(matches!(
            outcome.status,
            UploadStatus::Head | UploadStatus::Branch
        ));
    }
    let removed = sweeping.await.unwrap();
    sweep_in(&s, 0).await;
    assert!(removed > 0, "the sweep met no package before its upload");
    assert!(all.iter().all(|(meta, _)| has(&s, meta)));
}

#[tokio::test]
async fn a_version_whose_package_is_gone_is_not_stored() {
    let s = start().await;
    let a = s.pair("pc").await;
    let (mut meta, _) = version(s.dir.path(), "G", "gone", None);
    meta.device = a.device_id.clone();
    let id = meta.id.clone();
    let new = NewVersion {
        meta,
        pinned: false,
        label: None,
    };
    assert!(versions::insert_external(&s.state, new, false).await.is_err());
    assert!(versions::meta(&s.state.db, &id).await.unwrap().is_none());
}

#[tokio::test]
async fn temporary_files_nobody_touched_for_a_week_go() {
    let s = start().await;
    let data = &s.state.settings.data_dir;
    let old = std::time::SystemTime::UNIX_EPOCH;
    let copied = data.join("import/20260101120000/drive/Game");
    std::fs::create_dir_all(&copied).unwrap();
    let copy = std::fs::File::create(copied.join("backup.zip")).unwrap();
    // As rclone leaves it: with the time the file has at its source.
    copy.set_modified(old).unwrap();
    std::fs::write(data.join("tmp/half-an-upload"), "x").unwrap();
    std::fs::create_dir(data.join(".tmpRestore")).unwrap();
    let own = data.join("import/my-ludusavi-backup");
    std::fs::create_dir(&own).unwrap();
    let stray = data.join("blobs/notes.txt");
    std::fs::write(&stray, "x").unwrap();
    std::fs::create_dir_all(data.join("blobs/ab")).unwrap();
    let foreign = data.join("blobs/ab/copy.tar.zst");
    std::fs::write(&foreign, "x").unwrap();

    // A copy into the store that was cut off, before it got its name.
    std::fs::write(data.join("blobs/ab/.tmpCopy"), "x").unwrap();

    let left = || {
        [
            "blobs/ab/.tmpCopy",
            "import/20260101120000/drive/Game/backup.zip",
            "tmp/half-an-upload",
            ".tmpRestore",
        ]
        .map(|file| data.join(file).exists())
    };
    sweep_in(&s, 0).await;
    assert_eq!(left(), [true; 4], "a command at work next to the server");
    sweep_in(&s, 8).await;
    assert_eq!(left(), [false; 4]);
    sweep_in(&s, 80).await;
    assert!(data.join("spielstand.db").exists() && data.join("tmp").exists());
    assert!(own.exists(), "put there by a person to import it");
    assert!(stray.exists() && foreign.exists(), "not the server's files");
}

/// Purging a version removes its package at once; the same package may just come in again.
#[tokio::test(flavor = "multi_thread")]
async fn uploads_of_packages_whose_only_version_is_being_removed() {
    let s = start().await;
    let a = s.pair("pc").await;
    let mut again = vec![];
    for i in 0..40 {
        let (meta, blob) = version(s.dir.path(), &format!("G{i}"), &format!("state {i}"), None);
        s.upload_ok(&a, &meta, &blob).await;
        again.push((meta, blob));
    }
    for query in [
        "DELETE FROM device_bases",
        "UPDATE games SET head = NULL",
        "UPDATE versions SET deleted_at = '2020-01-01T00:00:00Z'",
    ] {
        sqlx::query(query).execute(&s.state.db).await.unwrap();
    }
    let state = s.state.clone();
    let purging = tokio::spawn(async move { gc::purge(&state).await.unwrap() });
    for (meta, blob) in &mut again {
        meta.id = spielstand_core::new_version_id(Utc::now());
        // A refused one waits in the agent's outbox and is sent again.
        let mut tries = 0;
        while !s.upload(&a, meta, blob).await.status().is_success() {
            tries += 1;
            assert!(tries < 5, "{} is never stored", meta.id);
        }
    }
    purging.await.unwrap();
    sweep_in(&s, 0).await;
    for (meta, _) in &again {
        assert!(versions::meta(&s.state.db, &meta.id).await.unwrap().is_some());
        assert!(has(&s, meta), "a version without its package");
    }
}

#[tokio::test]
async fn a_version_that_comes_out_of_the_trash_has_its_package() {
    let s = start().await;
    let a = s.pair("pc").await;
    let (v1, blob) = version(s.dir.path(), "G", "one", None);
    s.upload_ok(&a, &v1, &blob).await;
    let (v2, blob) = version(s.dir.path(), "G", "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &blob).await;
    sqlx::query("UPDATE versions SET deleted_at = ? WHERE id = ?")
        .bind(db::ts(Utc::now() - Duration::days(29)))
        .bind(&v1.id)
        .execute(&s.state.db)
        .await
        .unwrap();
    for days in [0, 31] {
        sweep_in(&s, days).await;
    }
    let mut conn = s.state.db.acquire().await.unwrap();
    assert!(known::keep(&mut conn, &v1.id).await.unwrap());
    drop(conn);
    assert_eq!(gc::purge(&s.state).await.unwrap(), 0);
    assert!(has(&s, &v1));
}
