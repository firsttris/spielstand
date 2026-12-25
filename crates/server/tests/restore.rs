//! A server rebuilt from its mirror: versions, marks, open conflicts and current states come back,
//! and what is damaged is named without costing the rest.

mod common;

use common::{mirror::*, *};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_protocol::UploadStatus;
use spielstand_server::{gc, known};

#[tokio::test]
async fn marks_set_after_the_copy_come_back() {
    let (s, _, m, v1, v2) = mirrored().await;
    patch(&s, &v1.id, json!({ "pinned": true, "label": "before the boss" })).await;
    patch(&s, &v2.id, json!({ "pinned": true })).await;
    m.sync(&s).await.unwrap();
    patch(&s, &v2.id, json!({ "pinned": false })).await;
    m.sync(&s).await.unwrap();

    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(row(&detail, &v1.id)["pinned"], true);
    assert_eq!(row(&detail, &v1.id)["label"], "before the boss");
    assert_eq!(row(&detail, &v2.id)["pinned"], false);
}

#[tokio::test]
async fn an_open_conflict_comes_back_and_a_settled_one_does_not() {
    let (s, _, m, v1, v2) = mirrored().await;
    let b = s.pair("deck").await;
    let (branch, blob) = version(s.dir.path(), GAME, "elsewhere", Some(&v1.id));
    assert_eq!(s.upload_ok(&b, &branch, &blob).await.status, UploadStatus::Branch);
    m.sync(&s).await.unwrap();

    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let (was, is) = (s.detail(DETAIL).await, fresh.detail(DETAIL).await);
    assert_eq!(is["openBranches"], json!([branch.id]));
    assert_eq!(is["conflictView"]["sides"], was["conflictView"]["sides"]);
    assert_eq!(row(&is, &branch.id)["isBranch"], true);

    let res = s
        .admin(Method::POST, "/api/games/Hades/resolve")
        .json(&json!({ "version": branch.id, "seen": seen(&was) }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    m.sync(&s).await.unwrap();
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(detail["head"], branch.id);
    assert_eq!(detail["openBranches"], json!([]));
    assert_eq!(row(&detail, &branch.id)["isBranch"], false);
    assert_eq!(row(&detail, &v2.id)["isBranch"], false);
}

#[tokio::test]
async fn one_damaged_package_costs_only_itself() {
    let (_lost, _, m, v1, v2) = mirrored().await;
    cut_off(&m.path(&format!("hades/{}.tar.zst", v1.id)));
    let fresh = start().await;
    let error = m.restore(&fresh).await.unwrap_err().to_string();
    assert!(error.contains(&v1.id) && !error.contains(&v2.id), "{error}");
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(detail["head"], v2.id);
    assert_eq!(detail["versions"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_damaged_current_state_is_named_and_comes_back_once_its_file_is_repaired() {
    let (s, _, m, v1, v2) = mirrored().await;
    patch(&s, &v2.id, json!({ "label": "the end" })).await;
    m.sync(&s).await.unwrap();
    let package = m.path(&format!("hades/{}.tar.zst", v2.id));
    let whole = std::fs::read(&package).unwrap();
    cut_off(&package);
    let fresh = start().await;
    let error = m.restore(&fresh).await.unwrap_err().to_string();
    assert!(error.contains("no current state for: Hades"), "{error}");
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(detail["head"], Value::Null);
    row(&detail, &v1.id);

    // The new server runs in between: what it does not know stays in the mirror.
    m.sync(&fresh).await.unwrap();
    std::fs::write(&package, whole).unwrap();
    assert_eq!(m.restore(&fresh).await.unwrap(), 1);
    let detail = fresh.detail(DETAIL).await;
    assert_eq!(detail["head"], v2.id);
    assert_eq!(row(&detail, &v2.id)["label"], "the end");
}

#[tokio::test]
async fn a_mirror_whose_current_states_are_gone_restores_the_versions_and_says_so() {
    let (s, a, m, _, v2) = mirrored().await;
    save(&s, &a, "Celeste", "peak", None).await;
    m.sync(&s).await.unwrap();
    let whole = std::fs::read(m.path("_state/heads.json")).unwrap();
    // An older version's empty server wrote its own list over them.
    for left in [Some("{}"), Some("not json"), None] {
        match left {
            Some(text) => std::fs::write(m.path("_state/heads.json"), text).unwrap(),
            None => std::fs::remove_file(m.path("_state/heads.json")).unwrap(),
        }
        let fresh = start().await;
        let error = m.restore(&fresh).await.unwrap_err().to_string();
        assert!(
            error.contains("no current state for: Celeste, Hades") && error.contains("heads.json"),
            "{error}"
        );
        let detail = fresh.detail(DETAIL).await;
        assert_eq!(detail["versions"].as_array().unwrap().len(), 2);

        std::fs::write(m.path("_state/heads.json"), &whole).unwrap();
        assert_eq!(m.restore(&fresh).await.unwrap(), 0);
        assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
    }
}

#[tokio::test]
async fn a_mirror_without_versions_is_no_success() {
    let error = Mirror::new().restore(&start().await).await.unwrap_err();
    assert!(error.to_string().contains("SPIELSTAND_MIRROR"), "{error}");
}

#[tokio::test]
async fn a_package_cut_off_by_an_interrupted_restore_is_fetched_again() {
    let (_lost, _, m, v1, v2) = mirrored().await;
    let fresh = start().await;
    for v in [&v1, &v2] {
        std::fs::create_dir_all(blob_of(&fresh, v).parent().unwrap()).unwrap();
        std::fs::write(blob_of(&fresh, v), "cut").unwrap();
    }
    assert_eq!(m.restore(&fresh).await.unwrap(), 2);
    for v in [&v1, &v2] {
        assert_eq!(std::fs::metadata(blob_of(&fresh, v)).unwrap().len(), v.blob_size);
    }
    // Also under a version that is in the database already, and when a PC uploads the save.
    cut_off(&blob_of(&fresh, &v1));
    assert_eq!(m.restore(&fresh).await.unwrap(), 0);
    assert_eq!(
        std::fs::metadata(blob_of(&fresh, &v1)).unwrap().len(),
        v1.blob_size
    );
}

#[tokio::test]
async fn imported_versions_alone_need_no_current_state() {
    let (s, m) = (start().await, Mirror::new());
    let a = s.pair("desktop").await;
    let v = save(&s, &a, GAME, "one", None).await;
    let import = "INSERT INTO devices (id, name, created_at) VALUES ('ludusavi-import', 'Import', '2026')";
    sqlx::query(import).execute(&s.state.db).await.unwrap();
    sqlx::query("UPDATE versions SET device = 'ludusavi-import'")
        .execute(&s.state.db)
        .await
        .unwrap();
    sqlx::query("UPDATE games SET head = NULL")
        .execute(&s.state.db)
        .await
        .unwrap();
    assert_eq!(m.sync(&s).await.unwrap(), 1);
    let fresh = start().await;
    assert_eq!(m.restore(&fresh).await.unwrap(), 1);
    row(&fresh.detail(DETAIL).await, &v.id);
    assert_eq!(m.sync(&fresh).await.unwrap(), 0);
}

#[tokio::test]
async fn a_server_from_an_old_backup_is_told_that_the_mirror_has_a_newer_current_state() {
    let (s, m) = (start().await, Mirror::new());
    let a = s.pair("desktop").await;
    let v1 = save(&s, &a, GAME, "one", None).await;
    m.sync(&s).await.unwrap();
    let old = backup_of(&s).await;
    let v2 = save(&s, &a, GAME, "two", Some(&v1.id)).await;
    m.sync(&s).await.unwrap();

    let result = m.restore(&old).await;
    let detail = old.detail(DETAIL).await;
    row(&detail, &v2.id);
    let told = result.is_err_and(|e| e.to_string().contains(&v2.id));
    assert!(told || detail["head"] == v2.id, "silently stays at the old state");
    assert_eq!(
        row(&detail, &v2.id)["pinned"],
        true,
        "retention waits for the choice"
    );
}

#[tokio::test]
async fn a_package_whose_record_is_gone_is_named() {
    let (_lost, _, m, v1, v2) = mirrored().await;
    std::fs::remove_file(m.path(&format!("hades/{}.json", v1.id))).unwrap();
    let fresh = start().await;
    let result = m.restore(&fresh).await;
    assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
    let error = result.unwrap_err().to_string();
    assert!(error.contains(&v1.id), "{error}");
}

#[tokio::test]
async fn damaged_marks_are_named() {
    let (s, _, m, v1, v2) = mirrored().await;
    patch(&s, &v1.id, json!({ "label": "before the boss" })).await;
    m.sync(&s).await.unwrap();
    cut_off(&m.path("_state/server.json"));
    let fresh = start().await;
    let result = m.restore(&fresh).await;
    assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
    let error = result.unwrap_err().to_string();
    assert!(error.contains("_state/server.json"), "{error}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_that_cannot_be_read_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let (s, a, m, _, _) = mirrored().await;
    save(&s, &a, "Celeste", "peak", None).await;
    m.sync(&s).await.unwrap();
    // The game has no current state, as an imported one.
    let heads = json!({ GAME: m.heads()[GAME] }).to_string();
    std::fs::write(m.path("_state/heads.json"), heads).unwrap();
    let locked = m.path("celeste");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let readable = std::fs::read_dir(&locked).is_ok(); // root reads everything
    let result = m.restore(&start().await).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    if !readable {
        let error = result.unwrap_err().to_string();
        assert!(error.contains("celeste"), "{error}");
    }
}

#[tokio::test]
async fn a_version_removed_for_good_still_connects_its_neighbours_after_a_restore() {
    let (s, a, m, v1, v2) = mirrored().await;
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    sqlx::query("UPDATE versions SET deleted_at = '2020-01-01T00:00:00Z' WHERE id = ?")
        .bind(&v2.id)
        .execute(&s.state.db)
        .await
        .unwrap();
    assert_eq!(gc::purge(&s.state).await.unwrap(), 1);
    // A server with its mirror configured removes the copy as well.
    for end in ["json", "tar.zst"] {
        std::fs::remove_file(m.path(&format!("hades/{}.{end}", v2.id))).unwrap();
    }
    m.sync(&s).await.unwrap();

    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let mut db = fresh.state.db.acquire().await.unwrap();
    assert_eq!(known::ancestors(&mut db, &v3.id).await.unwrap(), [v2.id, v1.id]);
}

/// The server's data is a backup from before the marks were set: they are only in the mirror.
#[tokio::test]
async fn marks_newer_than_the_backup_come_back_and_keep_their_versions() {
    let (s, a, m, v1, v2) = mirrored().await;
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    m.sync(&s).await.unwrap();
    patch(&s, &v2.id, json!({ "label": "mine" })).await;
    let old = backup_of(&s).await;
    for (id, expired) in [(&v1.id, "2020-01-01T00:00:00Z"), (&v3.id, "2020-01-01T00:00:00Z")] {
        sqlx::query("UPDATE versions SET deleted_at = ? WHERE id = ?")
            .bind(expired)
            .bind(id)
            .execute(&old.state.db)
            .await
            .unwrap();
    }
    // As long as nothing here holds it, only the mirror knows that `v3` is the current state.
    sqlx::query("UPDATE games SET head = NULL")
        .execute(&old.state.db)
        .await
        .unwrap();
    sqlx::query("DELETE FROM device_bases")
        .execute(&old.state.db)
        .await
        .unwrap();
    patch(&s, &v1.id, json!({ "pinned": true, "label": "before the boss" })).await;
    patch(&s, &v2.id, json!({ "label": "theirs" })).await;
    m.sync(&s).await.unwrap();

    assert_eq!(m.restore(&old).await.unwrap(), 0);
    assert_eq!(gc::purge(&old.state).await.unwrap(), 0);
    let detail = old.detail(DETAIL).await;
    assert_eq!(detail["head"], v3.id);
    row(&detail, &v3.id);
    assert_eq!(row(&detail, &v1.id)["pinned"], true);
    assert_eq!(row(&detail, &v1.id)["label"], "before the boss");
    assert_eq!(row(&detail, &v2.id)["label"], "mine", "what was set here stays");
    // The next round writes them back to the mirror as they are now.
    m.sync(&old).await.unwrap();
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    assert_eq!(row(&fresh.detail(DETAIL).await, &v1.id)["pinned"], true);
}
