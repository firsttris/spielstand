//! Offsite copy of every version (Google Drive through rclone, or any folder). The server is the
//! only writer; the mirror is read back only to rebuild a lost server (`restore`).

mod kept;
mod remotes;
mod restore;
mod settings;
mod state;

use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use spielstand_core::slug;
use spielstand_protocol::VersionMeta;

use crate::{
    app::AppState,
    blobs, db,
    versions::{self, is_version_id},
};

pub use kept::{earlier_settings, earlier_states};
pub use remotes::{LocalDir, Rclone, Remote, remote};
pub use restore::restore;

/// What the mirror keeps next to each package, enough to rebuild the database row. `pinned`,
/// `label` and `branch` are as they were when it was copied; what they are now is in
/// `state::ServerState`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub meta: VersionMeta,
    pub device_name: String,
    pub pinned: bool,
    pub label: Option<String>,
    pub branch: bool,
}

/// Where the package and the record of a version lie. The id becomes a file name, so one that
/// could lead out of the mirror is refused.
pub fn rel_paths(game: &str, id: &str) -> anyhow::Result<(String, String)> {
    anyhow::ensure!(is_version_id(id), "{id:?} is not a version id");
    let dir = Some(slug(game)).filter(|dir| !dir.is_empty());
    let dir = dir.as_deref().unwrap_or("_");
    Ok((format!("{dir}/{id}.tar.zst"), format!("{dir}/{id}.json")))
}

async fn copy_one(state: &AppState, remote: &dyn Remote, id: &str) -> anyhow::Result<()> {
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT v.*, d.name AS device_name FROM versions v JOIN devices d ON d.id = v.device WHERE v.id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await?;
    let record = Record {
        meta: versions::row_to_meta(&row)?,
        device_name: row.try_get("device_name")?,
        pinned: row.try_get("pinned")?,
        label: row.try_get("label")?,
        branch: row.try_get("branch")?,
    };
    let (blob_rel, json_rel) = rel_paths(&record.meta.game, id)?;
    let blob = blobs::path(&state.settings.blobs_dir(), &record.meta.blob_sha256);
    let size = tokio::fs::metadata(&blob).await.map(|m| m.len()).ok();
    anyhow::ensure!(
        size == Some(record.meta.blob_size),
        "its package is missing or cut off"
    );
    remote.put(&blob, &blob_rel).await?;
    state::put_json(state, remote, &record, &json_rel).await?;
    sqlx::query("UPDATE versions SET mirrored_at = ? WHERE id = ?")
        .bind(db::now())
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// How many problems a message names one by one.
const NAMED: usize = 5;

/// The first problems and how many more there are, for a message a person reads.
fn summary(problems: &[String]) -> String {
    let mut lines: Vec<String> = problems.iter().take(NAMED).cloned().collect();
    if problems.len() > NAMED {
        lines.push(format!("and {} more", problems.len() - NAMED));
    }
    lines.join("; ")
}

/// Copies every version the mirror lacks; returns how many were copied. One that cannot be
/// copied does not hold up the others: it is named in the error once they are done.
pub async fn sync_once(state: &AppState, remote: &dyn Remote) -> anyhow::Result<usize> {
    tokio::fs::create_dir_all(state.settings.tmp_dir()).await?;
    let before = state::claim(state, remote).await?;
    // A server from an old backup learns here what was removed since, and so does not forget it
    // for the mirror when it writes its own list.
    state::restore_removed(state, &before.removed).await?;
    let pending: Vec<(String,)> = sqlx::query_as(
        "SELECT id FROM versions WHERE mirrored_at IS NULL AND deleted_at IS NULL ORDER BY created_at",
    )
    .fetch_all(&state.db)
    .await?;
    // The marks go before the versions and the current states after them: whenever a round is
    // cut off, the mirror knows the marks of all it holds and names no state it lacks. Until the
    // marks are written again, they announce the versions as pending.
    settings::write(state, remote).await?;
    let marks = state::still_told(state, remote, before.marks).await?;
    state::write_marks(state, remote, marks.clone()).await?;
    let mut problems = vec![];
    for (id,) in &pending {
        if let Err(e) = copy_one(state, remote, id).await {
            problems.push(format!("{id}: {e:#}"));
        }
    }
    if problems.len() < pending.len() {
        state::write_marks(state, remote, marks).await?;
    }
    state::write_heads(state, remote, before.heads).await?;
    anyhow::ensure!(
        problems.is_empty(),
        "{} of {} versions were not copied: {}",
        problems.len(),
        pending.len(),
        summary(&problems)
    );
    Ok(pending.len())
}

pub async fn run(state: AppState) {
    let Some(spec) = state.settings.mirror.clone() else {
        return;
    };
    let remote = remote(&spec, &state.settings.rclone);
    loop {
        let result = sync_once(&state, remote.as_ref()).await;
        {
            let mut status = state.mirror_status.lock().unwrap();
            match result {
                Ok(_) => {
                    status.last_ok = Some(Utc::now());
                    status.last_error = None;
                }
                Err(e) => {
                    tracing::warn!("mirror: {e:#}");
                    status.last_error = Some(format!("{e:#}"));
                }
            }
        }
        tokio::select! {
            _ = state.mirror_wake.notified() => tokio::time::sleep(Duration::from_secs(5)).await,
            _ = tokio::time::sleep(Duration::from_secs(600)) => {}
        }
    }
}
