//! PCs with a game in a Wine prefix, with the real command line, and versions as an older agent made
//! them.

use spielstand_core::pack::{self, Source};

use super::{GAME, Pc, cli::Cli, make_prefix};

pub const MANIFEST: &str = "Hades:\n  files:\n    <winDocuments>/My Games/Hades:\n      tags: [save]\n";
pub const PREFIX: &str = "Games/Hades/pfx";
pub const HADES: &str = "Hades";

/// Sets the folders every PC looks for games in.
pub async fn look_in_games(s: &super::Server) {
    let get = s
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap();
    let devices: serde_json::Value = get.json().await.unwrap();
    for device in devices.as_array().unwrap() {
        let path = format!("/api/devices/{}/settings", device["id"].as_str().unwrap());
        let put = s.admin(reqwest::Method::PUT, &path);
        let put = put.json(&serde_json::json!({ "gameFolders": ["~/Games"] }));
        assert!(put.send().await.unwrap().status().is_success());
    }
}

pub async fn wine_pc(s: &super::Server, name: &str, users: &[&str]) -> Cli {
    let pc = Cli::named(s, name, MANIFEST).await;
    make_prefix(&pc.home.join(PREFIX), users);
    look_in_games(s).await;
    // Fetches these settings, which `sync` leaves to the service.
    assert!(pc.run(&["games"]).await.ok);
    pc
}

pub fn documents(user: &str) -> String {
    format!("{PREFIX}/drive_c/users/{user}/Documents")
}

/// The documents of the prefix of [`super::pc_in_prefix`].
pub const DOCUMENTS: &str = "pfx/drive_c/users/steamuser/Documents";

/// As plain Wine sets a profile up: its documents are the folder `name` of the home.
pub fn link_documents(pc: &Pc, name: &str) {
    let inside = pc.home.join(DOCUMENTS);
    std::fs::rename(&inside, pc.home.join(name)).unwrap();
    std::os::unix::fs::symlink(pc.home.join(name), inside).unwrap();
}

/// Makes what is on the disk of `pc` a version whose files are below `folder`, as an agent up to
/// 0.3.23 did, and forgets what only a newer one notes. It waits for its upload.
pub async fn back_up_as_before(pc: &Pc, folder: &str) -> String {
    let sources: Vec<Source> = pc
        .read_slots()
        .into_keys()
        .map(|name| Source {
            portable: format!("{folder}/{name}"),
            path: pc.save_file().with_file_name(name),
        })
        .collect();
    let id = spielstand_core::new_version_id(chrono::Utc::now());
    let blob = pc.home.with_file_name(&id);
    let packed = pack::pack(&sources, &blob).unwrap();
    let meta = spielstand_protocol::VersionMeta {
        id: id.clone(),
        game: GAME.into(),
        parent: pc.agent.store.base(GAME).await.unwrap().map(|b| b.version),
        device: pc.agent.config.device_id.clone(),
        created_at: chrono::Utc::now(),
        trigger: spielstand_protocol::Trigger::Session,
        session_seconds: Some(60),
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: None,
        title: None,
        merged_from: None,
    };
    pc.agent.store.record(&meta, &blob).await.unwrap();
    forget_names(pc).await;
    id
}

pub async fn forget_names(pc: &Pc) {
    let db = format!("sqlite://{}", pc.agent.dirs.db().display());
    let db = sqlx::SqlitePool::connect(&db).await.unwrap();
    sqlx::query("DELETE FROM file_names").execute(&db).await.unwrap();
}
