//! A mirror in a folder and what the mirror tests do with it.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use reqwest::Method;
use serde_json::Value;
use spielstand_protocol::VersionMeta;
use spielstand_server::{
    blobs, db,
    mirror::{self, Remote},
};

use super::*;

pub const GAME: &str = "Hades";
pub const DETAIL: &str = "/api/games/Hades";

pub struct Mirror {
    pub dir: tempfile::TempDir,
    pub remote: Box<dyn Remote>,
}

impl Mirror {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let remote = mirror::remote(&dir.path().to_string_lossy(), "rclone");
        Self { dir, remote }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    pub fn heads(&self) -> BTreeMap<String, String> {
        serde_json::from_slice(&std::fs::read(self.path("_state/heads.json")).unwrap()).unwrap()
    }

    pub async fn sync(&self, s: &TestServer) -> anyhow::Result<usize> {
        mirror::sync_once(&s.state, self.remote.as_ref()).await
    }

    pub async fn restore(&self, s: &TestServer) -> anyhow::Result<usize> {
        mirror::restore(&s.state, self.remote.as_ref()).await
    }

    /// Leaves the mirror as a server that did not write `server.json` yet.
    pub fn make_older(&self) {
        let _ = std::fs::remove_file(self.path("_state/server.json"));
    }
}

pub async fn save(
    s: &TestServer,
    a: &TestAgent,
    game: &str,
    content: &str,
    parent: Option<&str>,
) -> VersionMeta {
    let (meta, blob) = version(s.dir.path(), game, content, parent);
    s.upload_ok(a, &meta, &blob).await;
    meta
}

pub async fn patch(s: &TestServer, id: &str, body: Value) {
    let res = s
        .admin(Method::PATCH, &format!("/api/versions/{id}"))
        .json(&body)
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
}

pub fn row<'a>(detail: &'a Value, id: &str) -> &'a Value {
    detail["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["meta"]["id"] == id)
        .unwrap_or_else(|| panic!("{id} is missing"))
}

pub fn blob_of(s: &TestServer, meta: &VersionMeta) -> PathBuf {
    blobs::path(&s.state.settings.blobs_dir(), &meta.blob_sha256)
}

pub fn cut_off(path: &Path) {
    let bytes = std::fs::read(path).unwrap();
    std::fs::write(path, &bytes[..4]).unwrap();
}

/// A server with two versions of `GAME`, mirrored.
pub async fn mirrored() -> (TestServer, TestAgent, Mirror, VersionMeta, VersionMeta) {
    let (s, m) = (start().await, Mirror::new());
    let a = s.pair("desktop").await;
    let v1 = save(&s, &a, GAME, "one", None).await;
    let v2 = save(&s, &a, GAME, "two", Some(&v1.id)).await;
    assert_eq!(m.sync(&s).await.unwrap(), 2);
    (s, a, m, v1, v2)
}

/// A server on the database `s` has now, as from a backup put back later (without its packages:
/// what the mirror holds is not read from them again).
pub async fn backup_of(s: &TestServer) -> TestServer {
    let backup = s.dir.path().join("backup.db");
    sqlx::query("VACUUM INTO ?")
        .bind(backup.to_string_lossy().to_string())
        .execute(&s.state.db)
        .await
        .unwrap();
    let copy = db::open(&backup).await.unwrap();
    // `start_with` sets the password.
    sqlx::query("DELETE FROM admin").execute(&copy).await.unwrap();
    copy.close().await;
    start_with(|settings| {
        std::fs::create_dir_all(&settings.data_dir).unwrap();
        std::fs::copy(&backup, settings.data_dir.join("spielstand.db")).unwrap();
    })
    .await
}
