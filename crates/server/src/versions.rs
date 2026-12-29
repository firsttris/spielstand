//! Heads move only here, and only by compare-and-swap. A version whose parent is not the head
//! is kept as a branch with an open conflict, unless the saves say otherwise (`placement`);
//! nothing is ever dropped.

use spielstand_core::pack::content_hash;
use spielstand_protocol::{
    EventKind, PromoteOutcome, ServerMessage, UploadOutcome, UploadStatus, VersionMeta,
};

use crate::{
    app::AppState,
    blobs, db,
    error::{ApiResult, AppError},
    known, leftovers,
    placement::{self, Placed},
    same_saves,
};

mod choose;
mod read;
pub use choose::{continue_from, continue_on, insert_as_head, resolve};
pub use read::{exists, head_of, heads, meta, open_branches, row_to_meta, stored};

pub struct NewVersion {
    pub meta: VersionMeta,
    pub pinned: bool,
    pub label: Option<String>,
}

pub fn check_meta(meta: &VersionMeta, sha: &str, size: u64) -> Result<(), AppError> {
    if meta.blob_sha256 != sha || meta.blob_size != size {
        return Err(AppError::BadRequest("package does not match its manifest".into()));
    }
    if content_hash(&meta.files) != meta.content_hash {
        return Err(AppError::BadRequest(
            "content hash does not match the file list".into(),
        ));
    }
    Ok(())
}

/// Ids are file names in the mirror and parts of addresses: letters, digits and dashes only.
pub fn is_version_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Stores the row of a version whose package is in place.
pub(crate) async fn insert(
    tx: &mut sqlx::SqliteConnection,
    blobs_dir: &std::path::Path,
    v: &NewVersion,
    branch: bool,
) -> anyhow::Result<()> {
    let m = &v.meta;
    sqlx::query("INSERT OR IGNORE INTO games (id, head, updated_at) VALUES (?, NULL, ?)")
        .bind(&m.game)
        .bind(db::now())
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO versions (id, game, parent, device, created_at, trigger, session_seconds, content_hash,
            blob_sha256, blob_size, files_json, pinned, label, branch, prefix, title, merged_from)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&m.id)
    .bind(&m.game)
    .bind(&m.parent)
    .bind(&m.device)
    .bind(db::ts(m.created_at))
    .bind(serde_json::to_string(&m.trigger)?.trim_matches('"'))
    .bind(m.session_seconds.map(|s| s as i64))
    .bind(&m.content_hash)
    .bind(&m.blob_sha256)
    .bind(m.blob_size as i64)
    .bind(serde_json::to_string(&m.files)?)
    .bind(v.pinned)
    .bind(&v.label)
    .bind(branch)
    .bind(&m.prefix)
    .bind(&m.title)
    .bind(&m.merged_from)
    .execute(&mut *tx)
    .await?;
    // It may have been removed for good before and come again.
    sqlx::query("DELETE FROM removed_versions WHERE id = ?")
        .bind(&m.id)
        .execute(&mut *tx)
        .await?;
    // Looked up with the write lock held, which whoever removes a package holds too
    // (`blobs::remove_unused`, `leftovers`).
    anyhow::ensure!(
        tokio::fs::try_exists(blobs::path(blobs_dir, &m.blob_sha256)).await?,
        "the package of {} is gone; send it again",
        m.id
    );
    Ok(())
}

/// A head does not stay in the trash.
pub(crate) async fn try_move_head(
    tx: &mut sqlx::SqliteConnection,
    game: &str,
    to: &str,
    expected: Option<&str>,
) -> anyhow::Result<bool> {
    let done = sqlx::query("UPDATE games SET head = ?, updated_at = ? WHERE id = ? AND head IS ?")
        .bind(to)
        .bind(db::now())
        .bind(game)
        .bind(expected)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() != 1 {
        return Ok(false);
    }
    anyhow::ensure!(known::keep(tx, to).await?, "version {to} was removed");
    Ok(true)
}

/// A version a device holds does not stay in the trash.
async fn set_base(
    tx: &mut sqlx::SqliteConnection,
    device: &str,
    game: &str,
    version: &str,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO device_bases (device, game, version, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT (device, game) DO UPDATE SET version = excluded.version, updated_at = excluded.updated_at",
    )
    .bind(device)
    .bind(game)
    .bind(version)
    .bind(db::now())
    .execute(&mut *tx)
    .await?;
    anyhow::ensure!(known::keep(tx, version).await?, "version {version} was removed");
    Ok(())
}

async fn resolve_conflicts(
    tx: &mut sqlx::SqliteConnection,
    game: &str,
    device: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE conflicts SET resolved_at = ? WHERE game = ? AND resolved_at IS NULL AND (? IS NULL OR device = ?)",
    )
    .bind(db::now())
    .bind(game)
    .bind(device)
    .bind(device)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Stores an uploaded version from `device` and moves the head if its parent is the head, unless
/// the device `set_aside` that state for another one.
pub async fn upload(
    state: &AppState,
    device: &str,
    mut version: NewVersion,
    set_aside: bool,
    received: blobs::Received,
) -> ApiResult<UploadOutcome> {
    version.meta.device = device.to_string();
    // Only the server keeps both sides of a conflict; a device's state has one parent.
    version.meta.merged_from = None;
    if !is_version_id(&version.meta.id) {
        return Err(AppError::BadRequest("not a version id".into()));
    }
    check_meta(&version.meta, &received.sha256, received.size)?;
    let received = crate::upload_validation::validate(state, &version.meta, received).await?;
    let game = version.meta.game.clone();
    let id = version.meta.id.clone();

    let known: Option<(String,)> = sqlx::query_as("SELECT id FROM versions WHERE id = ?")
        .bind(&id)
        .fetch_optional(&state.db)
        .await?;
    if known.is_some() {
        return Ok(UploadOutcome {
            status: UploadStatus::Known,
            head: head_of(&state.db, &game).await?,
        });
    }
    leftovers::claim(&state.db, &received.sha256).await?;
    blobs::store(&state.settings.blobs_dir(), received).await?;

    let mut tx = state.db.begin().await?;
    insert(&mut tx, &state.settings.blobs_dir(), &version, false).await?;
    let Placed {
        status,
        held,
        overwritten,
    } = placement::place(&mut tx, device, &version.meta, set_aside).await?;
    if let Some(held) = held {
        set_base(&mut tx, device, &game, &held).await?;
    }
    tx.commit().await?;

    let text = match status {
        _ if overwritten => EventKind::Overwritten,
        UploadStatus::Branch => EventKind::Branched,
        _ => EventKind::Uploaded,
    };
    db::event(&state.db, Some(device), Some(&game), text).await?;
    if status == UploadStatus::Head {
        state.hub.broadcast_except(
            Some(device),
            ServerMessage::NewHead {
                game: game.clone(),
                version: id.clone(),
                device: device.to_string(),
            },
        );
    }
    state.mirror_wake.notify_one();
    Ok(UploadOutcome {
        status,
        head: head_of(&state.db, &game).await?,
    })
}

/// Inserts a version that did not come from an agent (import). It never moves
/// a head: imported history is offered in the timeline, loading it is the user's choice.
pub async fn insert_external(state: &AppState, version: NewVersion, branch: bool) -> anyhow::Result<bool> {
    // The write lock comes first: SQLite refuses at once, without waiting, a transaction that
    // has read and wants to write after another one wrote.
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    if exists(&mut tx, &version.meta.id).await? {
        return Ok(false);
    }
    insert(&mut tx, &state.settings.blobs_dir(), &version, branch).await?;
    tx.commit().await?;
    Ok(true)
}

/// An agent keeps its own branch ("keep mine"): head moves only if it is still `expected`. Only
/// this device's conflicts close: another device's open branch was not part of its question.
pub async fn promote(
    state: &AppState,
    device: &str,
    id: &str,
    expected: Option<&str>,
) -> ApiResult<PromoteOutcome> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT game FROM versions WHERE id = ? AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (game,) = row.ok_or(AppError::NotFound)?;
    let mut tx = state.db.begin().await?;
    // An unapproved `--extend` proposal backs up only for its proposing device: it cannot
    // promote a version to head before the web UI takes the proposal over.
    let promoted = if crate::custom_games::is_proposed_extension(&mut tx, device, &game).await? {
        false
    } else {
        try_move_head(&mut tx, &game, id, expected).await?
    };
    if promoted {
        sqlx::query("UPDATE versions SET branch = 0 WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        resolve_conflicts(&mut tx, &game, Some(device)).await?;
        let (hash,): (String,) = sqlx::query_as("SELECT content_hash FROM versions WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        same_saves::settle(&mut tx, &game, &hash).await?;
        set_base(&mut tx, device, &game, id).await?;
    }
    tx.commit().await?;
    if promoted {
        db::event(&state.db, Some(device), Some(&game), EventKind::KeptOwn).await?;
        state.hub.broadcast_except(
            Some(device),
            ServerMessage::NewHead {
                game: game.clone(),
                version: id.to_string(),
                device: device.to_string(),
            },
        );
        state.mirror_wake.notify_one();
    }
    Ok(PromoteOutcome {
        promoted,
        head: head_of(&state.db, &game).await?,
    })
}

fn sorted(mut ids: Vec<String>) -> Vec<String> {
    ids.sort();
    ids.dedup();
    ids
}

/// The disk of `device` now holds `version`. Choosing the head closes this device's branches.
pub async fn report_base(state: &AppState, device: &str, game: &str, version: &str) -> ApiResult<()> {
    let row: Option<(String,)> = sqlx::query_as("SELECT game FROM versions WHERE id = ?")
        .bind(version)
        .fetch_optional(&state.db)
        .await?;
    if row.map(|(g,)| g) != Some(game.to_string()) {
        return Err(AppError::BadRequest("unknown version for this game".into()));
    }
    let head = head_of(&state.db, game).await?;
    let mut tx = state.db.begin().await?;
    set_base(&mut tx, device, game, version).await?;
    if head.as_deref() == Some(version) {
        resolve_conflicts(&mut tx, game, Some(device)).await?;
    }
    tx.commit().await?;
    crate::alerts::settle(state, device, game, version).await?;
    Ok(())
}
