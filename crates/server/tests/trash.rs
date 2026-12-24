//! The trash as the person sees it: what is in it, until when, and how a version comes back.

mod common;

use chrono::{DateTime, Duration, Utc};
use common::{TestServer, start, version};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_server::{db, gc};

const GAME: &str = "Hades";

/// Two versions of a PC, the first one put into the trash `days` ago. Returns its id.
async fn with_one_in_the_trash(s: &TestServer, days: i64) -> String {
    let a = s.pair("desktop").await;
    let (v1, blob) = version(s.dir.path(), GAME, "one", None);
    s.upload_ok(&a, &v1, &blob).await;
    let (v2, blob) = version(s.dir.path(), GAME, "two", Some(&v1.id));
    s.upload_ok(&a, &v2, &blob).await;
    sqlx::query("UPDATE versions SET deleted_at = ?, created_at = ? WHERE id = ?")
        .bind(db::ts(Utc::now() - Duration::days(days)))
        .bind(db::ts(Utc::now() - Duration::days(400)))
        .bind(&v1.id)
        .execute(&s.state.db)
        .await
        .unwrap();
    v1.id
}

async fn keep(s: &TestServer, id: &str) -> u16 {
    s.admin(Method::PATCH, &format!("/api/versions/{id}"))
        .json(&json!({ "pinned": true, "label": null }))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn a_removed_version_is_listed_with_its_last_day_and_comes_back_for_good() {
    let s = start().await;
    let id = with_one_in_the_trash(&s, 10).await;
    let trash = s.detail("/api/games/Hades/trash").await;
    assert_eq!(trash[0]["meta"]["id"], json!(id));
    assert_eq!(trash[0]["deviceName"], "desktop");
    assert_eq!(trash[0]["meta"]["files"], json!([]), "left out");
    let gone: DateTime<Utc> = trash[0]["goneAt"].as_str().unwrap().parse().unwrap();
    assert_eq!((gone - Utc::now()).num_days(), gc::TRASH_DAYS - 10 - 1);

    assert_eq!(keep(&s, &id).await, 200);
    assert_eq!(s.detail("/api/games/Hades/trash").await, json!([]));
    gc::trash_expired(&s.state, Default::default()).await.unwrap();
    let detail = s.detail("/api/games/Hades").await;
    let ids: Vec<&Value> = detail["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| &v["meta"]["id"])
        .collect();
    assert!(ids.contains(&&json!(id)), "retention leaves it alone: {ids:?}");
}

#[tokio::test]
async fn one_that_is_gone_for_good_is_not_said_to_be_back() {
    let s = start().await;
    let id = with_one_in_the_trash(&s, gc::TRASH_DAYS + 1).await;
    assert_eq!(gc::purge(&s.state).await.unwrap(), 1);
    assert_eq!(keep(&s, &id).await, 404);
}
