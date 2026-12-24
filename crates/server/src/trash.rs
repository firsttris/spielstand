//! What retention put into the trash (`gc`): shown to the person, who can bring a version back
//! as long as its files are there.

use chrono::Duration;
use spielstand_protocol::TrashedVersion;
use sqlx::Row;

use crate::{app::AppState, db, gc::TRASH_DAYS, queries, versions};

/// The game's versions in the trash, newest first; without their file lists, like `queries::game`.
pub async fn of_game(state: &AppState, game: &str) -> anyhow::Result<Vec<TrashedVersion>> {
    let names = queries::device_names(state).await?;
    let rows = sqlx::query(
        "SELECT id, game, parent, device, created_at, trigger, session_seconds, content_hash, blob_sha256,
                blob_size, prefix, title, merged_from, label, deleted_at,
                '[]' AS files_json, json_array_length(files_json) AS file_count
         FROM versions WHERE game = ? AND deleted_at IS NOT NULL ORDER BY created_at DESC",
    )
    .bind(game)
    .fetch_all(&state.db)
    .await?;
    rows.iter()
        .map(|r| {
            let meta = versions::row_to_meta(r)?;
            Ok(TrashedVersion {
                device_name: names
                    .get(&meta.device)
                    .cloned()
                    .unwrap_or_else(|| meta.device.clone()),
                label: r.try_get("label")?,
                file_count: r.try_get("file_count")?,
                gone_at: db::parse(&r.try_get::<String, _>("deleted_at")?) + Duration::days(TRASH_DAYS),
                meta,
            })
        })
        .collect()
}

/// Marks a version *keep* or takes the mark away. A kept one comes out of the trash with it:
/// without the mark, retention would put it back there within the hour. `false` when the server
/// does not have the version (any more).
pub async fn set_pinned(state: &AppState, id: &str, pinned: bool) -> anyhow::Result<bool> {
    let done = sqlx::query(
        "UPDATE versions SET pinned = ?1, deleted_at = CASE WHEN ?1 THEN NULL ELSE deleted_at END WHERE id = ?2",
    )
    .bind(pinned)
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(done.rows_affected() == 1)
}
