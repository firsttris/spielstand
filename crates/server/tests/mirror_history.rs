//! What the mirror remembers beyond a server that knows less than it: one started from an old
//! backup, or one that could not restore everything.

mod common;

use common::{mirror::*, *};
use serde_json::{Value, json};
use spielstand_protocol::VersionMeta;
use spielstand_server::{gc, known, mirror::earlier_states, versions};

/// The lists of current states the mirror kept: name and content.
fn kept(m: &Mirror) -> Vec<(String, Value)> {
    let mut found: Vec<_> = std::fs::read_dir(m.path("_state"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?.to_string();
            let text = std::fs::read(&p).unwrap();
            name.starts_with("heads-")
                .then(|| (name, serde_json::from_slice(&text).unwrap()))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// A mirror whose current state is `v2`, and a server from a backup that knows only `v1`.
async fn old_backup() -> (TestServer, Mirror, VersionMeta, VersionMeta) {
    let (s, m) = (start().await, Mirror::new());
    let a = s.pair("desktop").await;
    let v1 = save(&s, &a, GAME, "one", None).await;
    m.sync(&s).await.unwrap();
    let old = backup_of(&s).await;
    let v2 = save(&s, &a, GAME, "two", Some(&v1.id)).await;
    m.sync(&s).await.unwrap();
    assert!(kept(&m).is_empty(), "a known state is only moved on from");
    (old, m, v1, v2)
}

#[tokio::test]
async fn a_current_state_the_server_does_not_know_is_kept_once_before_it_is_replaced() {
    let (old, m, v1, v2) = old_backup().await;
    m.sync(&old).await.unwrap();
    assert_eq!(m.heads()[GAME], v1.id);
    let once = kept(&m);
    assert_eq!(once.len(), 1);
    assert_eq!(once[0].1, json!({ GAME: v2.id }));

    let a = old.pair("desktop").await;
    save(&old, &a, GAME, "other", Some(&v1.id)).await;
    m.sync(&old).await.unwrap();
    assert_eq!(kept(&m), once);
    // The same list replaced again (a round cut off in between) is not kept twice.
    std::fs::write(m.path("_state/heads.json"), once[0].1.to_string()).unwrap();
    m.sync(&old).await.unwrap();
    assert_eq!(kept(&m), once);
}

#[tokio::test]
async fn only_the_newest_kept_lists_stay() {
    let (old, m, _, v2) = old_backup().await;
    for day in 10..35 {
        let name = format!("_state/heads-202001{day}T000000000Z-0123456789ab.json");
        std::fs::write(m.path(&name), "{}").unwrap();
    }
    m.sync(&old).await.unwrap();
    let left = kept(&m);
    assert_eq!(left.len(), 20);
    assert!(left[0].0.starts_with("heads-20200116"), "{}", left[0].0);
    assert_eq!(left[19].1, json!({ GAME: v2.id }));
}

/// `Hades` with a third version whose label was taken away again; its package in the mirror is
/// cut off and a new server restored the rest. Returns its whole package.
async fn unlabelled_and_damaged() -> (TestServer, Mirror, VersionMeta, Vec<u8>) {
    let (s, a, m, _, v2) = mirrored().await;
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    patch(&s, &v3.id, json!({ "label": "wrong" })).await;
    m.sync(&s).await.unwrap();
    patch(&s, &v3.id, json!({ "label": "" })).await;
    m.sync(&s).await.unwrap();
    let package = m.path(&format!("hades/{}.tar.zst", v3.id));
    let whole = std::fs::read(&package).unwrap();
    cut_off(&package);
    let fresh = start().await;
    assert!(m.restore(&fresh).await.is_err());
    (fresh, m, v3, whole)
}

#[tokio::test]
async fn a_label_taken_away_stays_away_through_a_partial_restore() {
    let (fresh, m, v3, whole) = unlabelled_and_damaged().await;
    m.sync(&fresh).await.unwrap();
    m.sync(&fresh).await.unwrap();
    std::fs::write(m.path(&format!("hades/{}.tar.zst", v3.id)), whole).unwrap();
    assert_eq!(m.restore(&fresh).await.unwrap(), 1);
    assert_eq!(row(&fresh.detail(DETAIL).await, &v3.id)["label"], Value::Null);
}

#[tokio::test]
async fn an_empty_mark_goes_with_its_version() {
    let (fresh, m, v3, _) = unlabelled_and_damaged().await;
    for file in ["json", "tar.zst"] {
        std::fs::remove_file(m.path(&format!("hades/{}.{file}", v3.id))).unwrap();
    }
    m.sync(&fresh).await.unwrap();
    let marks = std::fs::read_to_string(m.path("_state/server.json")).unwrap();
    assert!(!marks.contains(&v3.id), "{marks}");
}

#[tokio::test]
async fn a_restore_tells_which_state_was_current_before_an_old_backup_went_on() {
    let (old, m, v1, v2) = old_backup().await;
    let nothing = earlier_states(&old.state, m.remote.as_ref()).await.unwrap();
    assert!(nothing.is_empty(), "{nothing:?}");
    m.sync(&old).await.unwrap();

    let fresh = start().await;
    assert_eq!(m.restore(&fresh).await.unwrap(), 2);
    assert_eq!(fresh.detail(DETAIL).await["head"], v1.id);
    let told = earlier_states(&fresh.state, m.remote.as_ref()).await.unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains(GAME) && told[0].contains(&v2.id), "{told:?}");

    // Once the person continues from it, there is nothing left to say.
    let seen = serde_json::from_value(seen(&fresh.detail(DETAIL).await)).unwrap();
    let done = versions::continue_from(&fresh.state, GAME, &v2.id, &seen).await;
    assert!(done.is_ok());
    assert_eq!(fresh.detail(DETAIL).await["head"], v2.id);
    let told = earlier_states(&fresh.state, m.remote.as_ref()).await.unwrap();
    assert!(told.is_empty(), "{told:?}");
}

/// Removes a version for good; the copy in the mirror goes as with a mirror in the settings.
async fn remove_for_good(s: &TestServer, m: &Mirror, id: &str) {
    sqlx::query("UPDATE versions SET deleted_at = '2020-01-01T00:00:00Z' WHERE id = ?")
        .bind(id)
        .execute(&s.state.db)
        .await
        .unwrap();
    assert_eq!(gc::purge(&s.state).await.unwrap(), 1);
    for end in ["json", "tar.zst"] {
        std::fs::remove_file(m.path(&format!("hades/{id}.{end}"))).unwrap();
    }
}

#[tokio::test]
async fn the_history_of_removed_versions_survives_a_server_from_an_old_backup() {
    let (s, m) = (start().await, Mirror::new());
    let a = s.pair("desktop").await;
    let v1 = save(&s, &a, GAME, "one", None).await;
    m.sync(&s).await.unwrap();
    let old = backup_of(&s).await;
    let v2 = save(&s, &a, GAME, "two", Some(&v1.id)).await;
    let v3 = save(&s, &a, GAME, "three", Some(&v2.id)).await;
    m.sync(&s).await.unwrap();
    remove_for_good(&s, &m, &v2.id).await;
    m.sync(&s).await.unwrap();

    m.sync(&old).await.unwrap();
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    let mut db = fresh.state.db.acquire().await.unwrap();
    assert_eq!(known::ancestors(&mut db, &v3.id).await.unwrap(), [v2.id, v1.id]);
}

#[tokio::test]
async fn an_earlier_current_state_that_was_removed_is_not_offered() {
    let (old, m, _, v2) = old_backup().await;
    m.sync(&old).await.unwrap();
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    remove_for_good(&fresh, &m, &v2.id).await;
    let told = earlier_states(&fresh.state, m.remote.as_ref()).await.unwrap();
    assert!(told.is_empty(), "it cannot be loaded: {told:?}");
}

#[tokio::test]
async fn a_restored_server_knows_the_play_time_of_removed_versions() {
    let (s, _, m, v1, v2) = mirrored().await;
    let deck = s.pair("deck").await;
    let a = s.pair("laptop").await;
    save(&s, &a, GAME, "three", Some(&v2.id)).await;
    save(&s, &deck, GAME, "other two", Some(&v1.id)).await;
    let before = s.detail(DETAIL).await["conflictView"]["sides"].clone();
    assert_eq!(before[0]["playedSeconds"], 120);
    sqlx::query("DELETE FROM device_bases")
        .execute(&s.state.db)
        .await
        .unwrap();
    remove_for_good(&s, &m, &v2.id).await;
    m.sync(&s).await.unwrap();
    let fresh = start().await;
    m.restore(&fresh).await.unwrap();
    assert_eq!(fresh.detail(DETAIL).await["conflictView"]["sides"], before);
}
