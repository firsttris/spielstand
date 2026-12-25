//! What the server knows: heads, branches and versions, read only.

use spielstand_protocol::{HeadSummary, HeadsResponse, VersionMeta};

use crate::{app::AppState, db, known};

use super::sorted;

pub async fn head_of(db: &db::Db, game: &str) -> anyhow::Result<Option<String>> {
    let row: Option<(Option<String>,)> = sqlx::query_as("SELECT head FROM games WHERE id = ?")
        .bind(game)
        .fetch_optional(db)
        .await?;
    Ok(row.and_then(|(h,)| h))
}

pub async fn exists(conn: &mut sqlx::SqliteConnection, id: &str) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM versions WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row.is_some())
}

/// The branches of `game` whose conflict is still open, sorted.
pub async fn open_branches(conn: &mut sqlx::SqliteConnection, game: &str) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT version FROM conflicts WHERE game = ? AND resolved_at IS NULL ORDER BY version",
    )
    .bind(game)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(|(v,)| v).collect())
}

pub async fn heads(state: &AppState, device: &str) -> anyhow::Result<HeadsResponse> {
    let rows: Vec<(String, String, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT g.id, v.id, v.content_hash, v.device, v.created_at, d.name FROM games g
         JOIN versions v ON v.id = g.head LEFT JOIN devices d ON d.id = v.device",
    )
    .fetch_all(&state.db)
    .await?;
    let heads = rows
        .into_iter()
        .map(|(game, id, content_hash, device, created_at, device_name)| {
            (
                game,
                HeadSummary {
                    id,
                    content_hash,
                    device,
                    created_at: db::parse(&created_at),
                    device_name,
                },
            )
        })
        .collect();
    let open: Vec<(String,)> =
        sqlx::query_as("SELECT version FROM conflicts WHERE device = ? AND resolved_at IS NULL")
            .bind(device)
            .fetch_all(&state.db)
            .await?;
    let held = known::held_open(&mut *state.db.acquire().await?, device).await?;
    Ok(HeadsResponse {
        heads,
        open_branches: sorted(open.into_iter().map(|(v,)| v).chain(held).collect()),
        playing_elsewhere: Default::default(),
    })
}

pub fn row_to_meta(row: &sqlx::sqlite::SqliteRow) -> anyhow::Result<VersionMeta> {
    use sqlx::Row;
    let trigger: String = row.try_get("trigger")?;
    Ok(VersionMeta {
        id: row.try_get("id")?,
        game: row.try_get("game")?,
        parent: row.try_get("parent")?,
        device: row.try_get("device")?,
        created_at: db::parse(&row.try_get::<String, _>("created_at")?),
        trigger: serde_json::from_str(&format!("\"{trigger}\""))?,
        session_seconds: row
            .try_get::<Option<i64>, _>("session_seconds")?
            .map(|s| s as u64),
        content_hash: row.try_get("content_hash")?,
        blob_sha256: row.try_get("blob_sha256")?,
        blob_size: row.try_get::<i64, _>("blob_size")? as u64,
        files: serde_json::from_str(&row.try_get::<String, _>("files_json")?)?,
        prefix: row.try_get("prefix")?,
        title: row.try_get("title")?,
        merged_from: row.try_get("merged_from")?,
    })
}

/// Version `id`, also from the trash: a PC may still work with the heads of a minute ago.
pub async fn stored(db: &db::Db, id: &str) -> anyhow::Result<Option<VersionMeta>> {
    let row = sqlx::query("SELECT * FROM versions WHERE id = ?")
        .bind(id)
        .fetch_optional(db)
        .await?;
    row.as_ref().map(row_to_meta).transpose()
}

/// Version `id` unless it is in the trash.
pub async fn meta(db: &db::Db, id: &str) -> anyhow::Result<Option<VersionMeta>> {
    let row = sqlx::query("SELECT * FROM versions WHERE id = ? AND deleted_at IS NULL")
        .bind(id)
        .fetch_optional(db)
        .await?;
    row.as_ref().map(row_to_meta).transpose()
}
