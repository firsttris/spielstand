//! What a server writes to its mirror: nothing an empty server, an unreadable version or a strange
//! name does may cost a current state or reach outside. The way back is in `restore.rs`.

mod common;

use common::{mirror::*, *};
use serde_json::json;
use spielstand_protocol::VersionMeta;
use spielstand_server::{blobs, gc, home_paths, importer, mirror, versions};

#[tokio::test]
async fn an_empty_server_started_on_the_mirror_leaves_it_whole_for_the_restore() {
    let (_lost, _, m, _, v2) = mirrored().await;
    let fresh = start().await;
    let refused = m.sync(&fresh).await.unwrap_err().to_string();
    assert!(refused.contains("restore-from-mirror"), "{refused}");
    assert_eq!(m.heads()[GAME], v2.id);

    assert_eq!(m.restore(&fresh).await.unwrap(), 2);
    assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
    // From here on the mirror is the new server's.
    let a = fresh.pair("desktop").await;
    let v3 = save(&fresh, &a, GAME, "three", Some(&v2.id)).await;
    assert_eq!(m.sync(&fresh).await.unwrap(), 1);
    assert_eq!(m.heads()[GAME], v3.id);
}

#[tokio::test]
async fn an_empty_server_leaves_the_mirror_of_an_older_server_whole_too() {
    let (_lost, _, m, _, v2) = mirrored().await;
    m.make_older();
    let fresh = start().await;
    assert!(m.sync(&fresh).await.is_err());
    assert_eq!(m.restore(&fresh).await.unwrap(), 2);
    assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
    assert_eq!(m.sync(&fresh).await.unwrap(), 0, "and goes on with it");
}

#[tokio::test]
async fn a_new_server_a_pc_already_uploaded_to_neither_writes_nor_restores() {
    let (_lost, _, m, _, v2) = mirrored().await;
    let fresh = start().await;
    let a = fresh.pair("desktop").await;
    let other = save(&fresh, &a, GAME, "an old save", None).await;
    assert!(m.sync(&fresh).await.is_err());
    assert_eq!(m.heads()[GAME], v2.id);
    let refused = m.restore(&fresh).await.unwrap_err().to_string();
    assert!(refused.contains("empty data folder"), "{refused}");
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(detail["head"], other.id);
    assert_eq!(detail["versions"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_older_server_goes_on_with_its_own_mirror_after_the_update() {
    let (s, a, m, _, v2) = mirrored().await;
    m.make_older();
    // What retention removed here, but could not remove there.
    std::fs::copy(
        m.path(&format!("hades/{}.json", v2.id)),
        m.path("hades/20200101T000000000Z-0123456789ab.json"),
    )
    .unwrap();
    std::fs::write(m.path("hades/20200101T000000000Z-0123456789ab.tar.zst"), "x").unwrap();
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    assert_eq!(m.sync(&s).await.unwrap(), 1);
    assert_eq!(m.heads()[GAME], v3.id);
}

#[tokio::test]
async fn a_new_empty_mirror_gets_every_version() {
    let (s, _, _, _, v2) = mirrored().await;
    let other = Mirror::new();
    assert_eq!(other.sync(&s).await.unwrap(), 2);
    let fresh = start().await;
    assert_eq!(other.restore(&fresh).await.unwrap(), 2);
    assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
}

#[tokio::test]
async fn an_upload_replaces_a_cut_off_package_of_the_same_save() {
    let s = start().await;
    let a = s.pair("desktop").await;
    let (v, blob) = version(s.dir.path(), GAME, "one", None);
    std::fs::create_dir_all(blob_of(&s, &v).parent().unwrap()).unwrap();
    std::fs::write(blob_of(&s, &v), "cut").unwrap();
    s.upload_ok(&a, &v, &blob).await;
    assert_eq!(std::fs::metadata(blob_of(&s, &v)).unwrap().len(), v.blob_size);
}

#[tokio::test]
async fn versions_that_went_elsewhere_while_the_mirror_was_away_are_copied_when_it_is_back() {
    let (s, a, m, _, v2) = mirrored().await;
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    let mount_point = Mirror::new();
    assert_eq!(mount_point.sync(&s).await.unwrap(), 3);
    assert_eq!(m.sync(&s).await.unwrap(), 1);
    assert_eq!(m.heads()[GAME], v3.id);
    let fresh = start().await;
    assert_eq!(m.restore(&fresh).await.unwrap(), 3);
}

/// Takes `meta` over as an import does: with the same id on every server.
async fn import(s: &TestServer, meta: &VersionMeta, blob: &std::path::Path) {
    let device = importer::IMPORT_DEVICE;
    sqlx::query("INSERT INTO devices (id, name, created_at) VALUES (?, 'Import', '2026')")
        .bind(device)
        .execute(&s.state.db)
        .await
        .unwrap();
    blobs::store_file(&s.state.settings.blobs_dir(), blob, &meta.blob_sha256)
        .await
        .unwrap();
    let version = versions::NewVersion {
        meta: VersionMeta {
            device: device.into(),
            ..meta.clone()
        },
        pinned: false,
        label: None,
    };
    assert!(versions::insert_external(&s.state, version, false).await.unwrap());
}

#[tokio::test]
async fn importing_the_same_backups_again_does_not_make_the_mirror_ours() {
    let (s, _, m, _, v2) = mirrored().await;
    let (backup, blob) = version(s.dir.path(), "Celeste", "peak", None);
    import(&s, &backup, &blob).await;
    m.sync(&s).await.unwrap();

    let fresh = start().await;
    import(&fresh, &backup, &blob).await;
    assert!(m.sync(&fresh).await.is_err());
    assert_eq!(m.heads()[GAME], v2.id);
    assert_eq!(m.restore(&fresh).await.unwrap(), 2);
    assert_eq!(fresh.detail("/api/games/Hades").await["head"], v2.id);
}

#[tokio::test]
async fn one_unreadable_version_does_not_stop_the_mirror() {
    let (s, a, m, _, v2) = mirrored().await;
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    let c1 = save(&s, &a, "Celeste", "peak", None).await;
    let package = std::fs::read(blob_of(&s, &v3)).unwrap();
    std::fs::remove_file(blob_of(&s, &v3)).unwrap();
    let error = m.sync(&s).await.unwrap_err().to_string();
    assert!(error.contains(&v3.id) && !error.contains(&c1.id), "{error}");
    assert_eq!(m.heads()["Celeste"], c1.id);
    assert_eq!(m.heads()[GAME], v2.id, "the newest state the mirror holds");

    std::fs::write(blob_of(&s, &v3), package).unwrap();
    assert_eq!(m.sync(&s).await.unwrap(), 1);
    assert_eq!(m.heads()[GAME], v3.id);
}

#[tokio::test]
async fn an_id_that_is_a_path_is_refused() {
    let (s, a, m, v1, _) = mirrored().await;
    let long = "a".repeat(65);
    for id in ["../../escaped", "a/b", "", "..", "a.b", "ä", long.as_str()] {
        let (mut meta, blob) = version(s.dir.path(), "Celeste", "peak", None);
        meta.id = id.to_string();
        assert_eq!(s.upload(&a, &meta, &blob).await.status(), 400, "{id:?}");
    }
    // Nor from a record someone put into the mirror.
    let record = m.path(&format!("hades/{}.json", v1.id));
    let text = std::fs::read_to_string(&record).unwrap();
    std::fs::write(&record, text.replace(&v1.id, "../../escaped")).unwrap();
    let fresh = start().await;
    let error = m.restore(&fresh).await.unwrap_err().to_string();
    assert!(error.contains("escaped"), "{error}");
    assert_eq!(
        fresh.detail(DETAIL).await["versions"].as_array().unwrap().len(),
        1
    );
}

#[tokio::test]
async fn a_game_named_with_symbols_only_stays_in_the_mirror() {
    let (s, m) = (start().await, Mirror::new());
    let a = s.pair("desktop").await;
    let v = save(&s, &a, "???", "one", None).await;
    m.sync(&s).await.unwrap();
    let files = m.remote.list().await.unwrap();
    assert!(
        files.iter().any(|f| f.ends_with(&format!("/{}.json", v.id))),
        "{files:?}"
    );
    assert_eq!(m.restore(&start().await).await.unwrap(), 1);
}

#[tokio::test]
async fn a_rewritten_home_reaches_the_mirror() {
    let (s, _, m, v1, _) = mirrored().await;
    sqlx::query(
        "UPDATE versions SET files_json = replace(files_json, '<home>', '/var/home/tris') WHERE id = ?",
    )
    .bind(&v1.id)
    .execute(&s.state.db)
    .await
    .unwrap();
    sqlx::query("UPDATE devices SET report = ?")
        .bind(json!({ "games": [{ "location": "/var/home/tris/x" }] }).to_string())
        .execute(&s.state.db)
        .await
        .unwrap();
    assert_eq!(home_paths::normalize(&s.state.db).await.unwrap(), 1);
    assert_eq!(m.sync(&s).await.unwrap(), 1);
}

#[tokio::test]
async fn the_rules_hold_through_rclone() {
    if std::process::Command::new("rclone")
        .arg("version")
        .output()
        .is_err()
    {
        eprintln!("rclone is not installed; skipped (CI installs it)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    // The folder does not exist before the first round.
    let spec = format!(":local:{}/Spielstand", dir.path().display());
    let remote = mirror::remote(&spec, "rclone");
    let s = start().await;
    let a = s.pair("desktop").await;
    let v = save(&s, &a, GAME, "one", None).await;
    assert_eq!(mirror::sync_once(&s.state, remote.as_ref()).await.unwrap(), 1);
    assert_eq!(mirror::sync_once(&s.state, remote.as_ref()).await.unwrap(), 0);
    patch(&s, &v.id, json!({ "pinned": true })).await;
    mirror::sync_once(&s.state, remote.as_ref()).await.unwrap();

    let fresh = start().await;
    assert!(mirror::sync_once(&fresh.state, remote.as_ref()).await.is_err());
    assert_eq!(mirror::restore(&fresh.state, remote.as_ref()).await.unwrap(), 1);
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(detail["head"], v.id);
    assert_eq!(row(&detail, &v.id)["pinned"], true);
}

#[tokio::test]
async fn a_version_the_mirror_only_announced_is_copied_when_the_mirror_is_back() {
    let (s, a, m, _, v2) = mirrored().await;
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    // The disk goes away in the middle of the round: the marks are written, the version is not.
    let away = m.path("away");
    std::fs::rename(m.path("hades"), &away).unwrap();
    std::fs::write(m.path("hades"), "").unwrap();
    assert!(m.sync(&s).await.is_err());
    // Until it is back, the server writes into the empty mount point.
    let mount_point = Mirror::new();
    mount_point.sync(&s).await.unwrap();
    std::fs::remove_file(m.path("hades")).unwrap();
    std::fs::rename(&away, m.path("hades")).unwrap();

    m.sync(&s).await.unwrap();
    assert!(m.path(&format!("hades/{}.tar.zst", v3.id)).exists());
    assert_eq!(m.restore(&start().await).await.unwrap(), 3);
}

/// A WebDAV server without times or checksums, as rclone knows several.
struct WebDav(std::process::Child, String);

impl WebDav {
    async fn start(root: &std::path::Path) -> Option<Self> {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let address = format!("127.0.0.1:{port}");
        let child = std::process::Command::new("rclone")
            .args(["serve", "webdav", "--addr", &address])
            .arg(root)
            .stderr(std::process::Stdio::null())
            .spawn()
            .ok()?;
        let server = Self(
            child,
            format!(":webdav,url='http://{address}',vendor=other:Spielstand"),
        );
        for _ in 0..100 {
            if std::net::TcpStream::connect(&address).is_ok() {
                return Some(server);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("rclone serve webdav does not answer");
    }
}

impl Drop for WebDav {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test]
async fn a_new_current_state_reaches_a_remote_without_times_and_checksums() {
    let dir = tempfile::tempdir().unwrap();
    let Some(dav) = WebDav::start(dir.path()).await else {
        eprintln!("rclone is not installed; skipped (CI installs it)");
        return;
    };
    let remote = mirror::remote(&dav.1, "rclone");
    let s = start().await;
    let a = s.pair("desktop").await;
    let v1 = save(&s, &a, GAME, "one", None).await;
    mirror::sync_once(&s.state, remote.as_ref()).await.unwrap();
    let v2 = save(&s, &a, GAME, "two", Some(&v1.id)).await;
    mirror::sync_once(&s.state, remote.as_ref()).await.unwrap();

    let fresh = start().await;
    assert_eq!(mirror::restore(&fresh.state, remote.as_ref()).await.unwrap(), 2);
    assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
}

#[tokio::test]
async fn importing_all_the_mirror_holds_does_not_cost_its_labels() {
    let (s, m) = (start().await, Mirror::new());
    let (backup, blob) = version(s.dir.path(), GAME, "peak", None);
    import(&s, &backup, &blob).await;
    m.sync(&s).await.unwrap();
    patch(&s, &backup.id, json!({ "pinned": true, "label": "the end" })).await;
    m.sync(&s).await.unwrap();

    let fresh = start().await;
    import(&fresh, &backup, &blob).await;
    let _ = m.sync(&fresh).await;
    let rebuilt = start().await;
    m.restore(&rebuilt).await.unwrap();
    let detail = rebuilt.detail(DETAIL).await;
    assert_eq!(row(&detail, &backup.id)["label"], "the end");
    // The marks come back to a server that has the import already, too.
    m.restore(&fresh).await.unwrap();
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(row(&detail, &backup.id)["label"], "the end");
    assert_eq!(row(&detail, &backup.id)["pinned"], true);
}

#[tokio::test]
async fn retention_deletes_nothing_from_the_mirror_of_another_server() {
    let (s, m) = (start().await, Mirror::new());
    let a = s.pair("desktop").await;
    save(&s, &a, GAME, "one", None).await;
    let (backup, blob) = version(s.dir.path(), "Celeste", "peak", None);
    import(&s, &backup, &blob).await;
    m.sync(&s).await.unwrap();

    let spec = m.dir.path().to_string_lossy().to_string();
    let fresh = start_with(|settings| settings.mirror = Some(spec)).await;
    import(&fresh, &backup, &blob).await;
    assert!(m.sync(&fresh).await.is_err());
    sqlx::query("UPDATE versions SET deleted_at = '2020-01-01T00:00:00.000Z'")
        .execute(&fresh.state.db)
        .await
        .unwrap();
    assert_eq!(gc::purge(&fresh.state).await.unwrap(), 1);
    assert!(m.path(&format!("celeste/{}.tar.zst", backup.id)).exists());
}
