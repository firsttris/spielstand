mod common;

use common::{GAME, pc, pc_with_scanner, server};
use spielstand_agent::{Outcome, disk::UnstableSnapshot, engine::Scanner, settings::Sources};
use spielstand_core::portable::Anchors;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Changes the save on every discovery call, deterministically crossing each capture's
/// before/after checks without depending on filesystem event timing.
struct WritingScanner {
    home: PathBuf,
    writes: AtomicUsize,
}

impl WritingScanner {
    fn save(&self) -> PathBuf {
        self.home.join(".local/share/EldenRing/ER0000.sl2")
    }
}

impl Scanner for WritingScanner {
    fn anchors(&self) -> Anchors {
        Anchors {
            home: self.home.clone(),
            roots: vec![],
            windows: None,
        }
    }
    fn save_files(&self, _: &str) -> std::io::Result<Vec<PathBuf>> {
        let path = self.save();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let n = self.writes.fetch_add(1, Ordering::SeqCst);
        std::fs::write(&path, format!("local write {n}")).unwrap();
        Ok(vec![path])
    }
    fn is_config(&self, _: &str, _: &str) -> bool {
        false
    }
    fn save_files_for_deciding(&self, game: &str) -> std::io::Result<Vec<PathBuf>> {
        self.save_files(game)
    }
    fn begin_pass(&self) {}
    fn end_pass(&self) {}
    fn pause(&self, _: bool) {}
    fn games_with_saves(&self) -> Vec<String> {
        vec![GAME.into()]
    }
    fn steam_cloud(&self, _: &str) -> bool {
        false
    }
    fn game_for_steam_app(&self, _: u32) -> Option<String> {
        None
    }
    fn install_dirs(&self) -> Vec<(String, PathBuf)> {
        vec![]
    }
    fn shortcut_dirs(&self) -> Vec<(String, PathBuf)> {
        vec![]
    }
    fn configure(&self, _: Vec<PathBuf>, _: Vec<PathBuf>, _: BTreeMap<String, PathBuf>) {}
    fn own_prefix(&self, _: &str) -> Option<PathBuf> {
        None
    }
    fn find_title(&self, name: &str) -> Option<String> {
        (name == GAME).then(|| name.into())
    }
    fn in_manifest(&self, name: &str) -> bool {
        name == GAME
    }
}

#[tokio::test]
async fn unstable_safety_snapshot_blocks_restore_and_launch_keeps_local_saves() {
    let s = server().await;
    let source = pc(&s, "source", false).await;
    source.write_save("remote state");
    source.agent.after_session(GAME, 1).await.unwrap();
    let remote = spielstand_server::versions::head_of(&s.state.db, GAME)
        .await
        .unwrap()
        .unwrap();
    let target = pc_with_scanner(&s, "target", |home| {
        (
            Arc::new(WritingScanner {
                home: home.into(),
                writes: AtomicUsize::new(0),
            }),
            Sources::default(),
        )
    })
    .await;
    let error = target.agent.restore_version(GAME, &remote).await.unwrap_err();
    assert!(error.downcast_ref::<UnstableSnapshot>().is_some(), "{error:#}");
    assert!(target.read_save().unwrap().starts_with("local write"));
    assert!(target.agent.store.base(GAME).await.unwrap().is_none());
    assert!(target.agent.store.pending().await.unwrap().is_empty());
    assert_eq!(target.agent.prepare_launch(GAME).await, Outcome::Offline);
    assert!(target.read_save().unwrap().starts_with("local write"));
    assert!(target.agent.store.base(GAME).await.unwrap().is_none());
}

/// A package from an agent before manifests were derived from the archived bytes: the save
/// changed between hashing and packing. The server now refuses such packages.
async fn enqueue_stale_package(pc: &common::Pc) {
    stale_package_of(pc, "Old Game").await;
}

/// A package for `game` the server refuses: its manifest hash is not of the archived bytes, as
/// an older agent wrote it when a save changed between hashing and packing.
async fn stale_package_of(pc: &common::Pc, game: &str) -> spielstand_protocol::VersionMeta {
    let dir = pc.home.join("stale");
    std::fs::create_dir_all(&dir).unwrap();
    let save = dir.join("save");
    std::fs::write(&save, "packed").unwrap();
    let blob = dir.join("package.tar.zst");
    let packed = spielstand_core::pack::pack(
        &[spielstand_core::pack::Source {
            path: save,
            portable: "<home>/stale/save".into(),
        }],
        &blob,
    )
    .unwrap();
    let mut files = packed.files;
    files[0].sha256 = spielstand_core::pack::sha256_hex(b"hashed");
    let now = chrono::Utc::now();
    let meta = spielstand_protocol::VersionMeta {
        id: spielstand_core::new_version_id(now),
        game: game.into(),
        parent: None,
        device: pc.agent.config.device_id.clone(),
        created_at: now,
        trigger: spielstand_protocol::Trigger::Session,
        session_seconds: None,
        content_hash: spielstand_core::pack::content_hash(&files),
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files,
        prefix: None,
        title: None,
        merged_from: None,
    };
    pc.agent.store.enqueue(&meta, &blob).await.unwrap();
    meta
}

#[tokio::test]
async fn a_package_the_server_refuses_does_not_hold_back_later_backups() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    enqueue_stale_package(&desktop).await;
    desktop.write_save("level 2");
    let outcome = desktop.agent.after_session(GAME, 60).await.unwrap();
    assert_eq!(outcome, Outcome::Uploaded);
    let head = spielstand_server::versions::head_of(&s.state.db, GAME)
        .await
        .unwrap();
    assert!(head.is_some(), "the new save never reached the server");
}

#[tokio::test]
async fn a_refused_base_is_packed_again_and_kept_aside() {
    // An older agent packed this game's save while it changed: the server refuses the package,
    // and the agent believed the disk held that version, so it saw nothing new to back up
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("level 2");
    let stale = stale_package_of(&desktop, GAME).await;
    let disk = spielstand_core::pack::describe(&[spielstand_core::pack::Source {
        path: desktop.save_file(),
        portable: "<home>/save".into(),
    }])
    .unwrap();
    desktop
        .agent
        .store
        .set_base(
            GAME,
            &spielstand_agent::store::Base {
                version: stale.id.clone(),
                content_hash: spielstand_core::pack::content_hash(&disk),
            },
        )
        .await
        .unwrap();
    let _ = desktop.agent.after_session(GAME, 60).await.unwrap();

    let head = spielstand_server::versions::head_of(&s.state.db, GAME)
        .await
        .unwrap();
    assert!(head.is_some(), "the save never reached the server");
    assert_ne!(head.as_deref(), Some(stale.id.as_str()));
    assert_eq!(
        desktop.agent.store.pending_count().await.unwrap(),
        0,
        "the refused package is retried"
    );
    let rejected = desktop.agent.dirs.outbox().join("rejected");
    assert!(
        rejected.join(format!("{}.tar.zst", stale.id)).exists(),
        "the refused package is lost"
    );
    // Once more: nothing is retried or packed again
    assert_eq!(
        desktop.agent.after_session(GAME, 60).await.unwrap(),
        Outcome::UpToDate
    );
}
