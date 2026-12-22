//! Retention: old versions go to the trash (hidden; one comes out again when a PC turns out to
//! hold its saves), and after `TRASH_DAYS` their packages are removed. Protected versions never go.

use std::time::Duration;

use chrono::Utc;
use spielstand_core::retention::{self, Item, Policy};
use sqlx::AssertSqlSafe;

use crate::{app::AppState, blobs, db, importer::IMPORT_DEVICE, leftovers, mirror};

pub const TRASH_DAYS: i64 = 30;

/// The versions that are never removed, whatever their age.
const PROTECTED: &str = "SELECT id FROM versions WHERE pinned = 1
     UNION SELECT head FROM games WHERE head IS NOT NULL
     UNION SELECT version FROM device_bases
     UNION SELECT version FROM conflicts WHERE resolved_at IS NULL
     UNION SELECT lost FROM alerts WHERE dismissed_at IS NULL";

async fn protected_ids(state: &AppState) -> anyhow::Result<std::collections::BTreeSet<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(PROTECTED).fetch_all(&state.db).await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Takes protected versions out of the trash: servers before protected fewer of them, and a person
/// can mark one *keep* just after it went there. It would be hidden there and yet never removed.
async fn untrash_protected(state: &AppState) -> anyhow::Result<()> {
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE versions SET deleted_at = NULL WHERE deleted_at IS NOT NULL AND id IN ({PROTECTED})"
    )))
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Moves expired versions to the trash; returns how many.
pub async fn trash_expired(state: &AppState, policy: Policy) -> anyhow::Result<usize> {
    untrash_protected(state).await?;
    let protected = protected_ids(state).await?;
    let rows: Vec<(String, String, String, String)> =
        sqlx::query_as("SELECT id, game, device, created_at FROM versions WHERE deleted_at IS NULL")
            .fetch_all(&state.db)
            .await?;
    let items: Vec<Item> = rows
        .into_iter()
        .map(|(id, game, device, created_at)| Item {
            protected: protected.contains(&id),
            id,
            game,
            device,
            created_at: db::parse(&created_at),
        })
        .collect();
    let expired = retention::expired(&items, Utc::now(), policy);
    // Looked up again in the same statement: one may have become a head or a base meanwhile.
    let done = sqlx::query(AssertSqlSafe(format!(
        "UPDATE versions SET deleted_at = ? WHERE id IN (SELECT value FROM json_each(?))
         AND deleted_at IS NULL AND id NOT IN ({PROTECTED})"
    )))
    .bind(db::now())
    .bind(serde_json::to_string(&expired)?)
    .execute(&state.db)
    .await?;
    Ok(done.rows_affected() as usize)
}

/// Removes version `id` if it is still long enough in the trash and nothing needs it; its place
/// in the history stays in `removed_versions`.
async fn remove(state: &AppState, id: &str, cutoff: &str) -> anyhow::Result<bool> {
    let mut tx = state.db.begin().await?;
    let done = sqlx::query(AssertSqlSafe(format!(
        "INSERT OR REPLACE INTO removed_versions (id, game, parent, merged_from, content_hash, session_seconds)
         SELECT id, game, parent, merged_from, CASE trigger WHEN 'import' THEN NULL ELSE content_hash END,
             session_seconds
         FROM versions WHERE id = ? AND deleted_at < ? AND id NOT IN ({PROTECTED})"
    )))
    .bind(id)
    .bind(cutoff)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    for query in [
        "DELETE FROM conflicts WHERE version = ?",
        "DELETE FROM versions WHERE id = ?",
    ] {
        sqlx::query(query).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Removes versions that sat in the trash long enough, with their packages and mirror copies.
pub async fn purge(state: &AppState) -> anyhow::Result<usize> {
    let cutoff = db::ts(Utc::now() - chrono::Duration::days(TRASH_DAYS));
    // Another server can have imported the same version, and the mirror may be its own: the copy
    // there goes only if this server made it.
    let rows: Vec<(String, String, String, bool)> = sqlx::query_as(
        "SELECT id, game, blob_sha256, mirrored_at IS NOT NULL OR device != ? FROM versions
         WHERE deleted_at < ?",
    )
    .bind(IMPORT_DEVICE)
    .bind(&cutoff)
    .fetch_all(&state.db)
    .await?;
    let remote = state
        .settings
        .mirror
        .as_ref()
        .map(|m| mirror::remote(m, &state.settings.rclone));
    let mut removed = 0;
    for (id, game, sha, own_copy) in &rows {
        if !remove(state, id, &cutoff).await? {
            continue;
        }
        removed += 1;
        blobs::remove_unused(&state.db, &state.settings.blobs_dir(), sha).await?;
        if *own_copy
            && let Some(remote) = &remote
            && let Ok((blob_rel, json_rel)) = mirror::rel_paths(game, id)
        {
            let _ = remote.delete(&blob_rel).await;
            let _ = remote.delete(&json_rel).await;
        }
    }
    Ok(removed)
}

pub async fn run(state: AppState) {
    loop {
        if let Err(e) = trash_expired(&state, Policy::default()).await {
            tracing::warn!("retention: {e:#}");
        }
        if let Err(e) = purge(&state).await {
            tracing::warn!("purge: {e:#}");
        }
        if let Err(e) = leftovers::sweep(&state, Utc::now()).await {
            tracing::warn!("leftovers: {e:#}");
        }
        let _ = sqlx::query("DELETE FROM sessions WHERE expires_at < ?")
            .bind(db::now())
            .execute(&state.db)
            .await;
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
}
