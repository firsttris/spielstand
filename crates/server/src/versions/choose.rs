//! What a person decided in the web UI: the head moves only if it is still the one they saw.

use spielstand_protocol::{ErrorCode, EventKind, SeenState, ServerMessage, refusals};

use crate::{
    app::AppState,
    db,
    error::{ApiResult, AppError},
};

use super::{NewVersion, insert, read::open_branches, resolve_conflicts, sorted, try_move_head};

/// Moves the head to `id` if the game still is what the web UI showed: the head by
/// compare-and-swap, the open branches checked under the same write lock. Closes every open
/// conflict, since the person saw all of them.
async fn move_head_from_seen(
    tx: &mut sqlx::SqliteConnection,
    game: &str,
    id: &str,
    seen: &SeenState,
) -> ApiResult<()> {
    let changed = || AppError::refused(ErrorCode::StateChanged, refusals::CHANGED);
    if !try_move_head(tx, game, id, seen.head.as_deref()).await? {
        return Err(changed());
    }
    if open_branches(tx, game).await? != sorted(seen.open_branches.clone()) {
        return Err(changed());
    }
    sqlx::query("UPDATE versions SET branch = 0 WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    resolve_conflicts(tx, game, None).await?;
    Ok(())
}

async fn version_of_game(state: &AppState, game: &str, id: &str) -> ApiResult<String> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT game, device FROM versions WHERE id = ? AND deleted_at IS NULL")
            .bind(id)
            .fetch_optional(&state.db)
            .await?;
    let (version_game, device) = row.ok_or(AppError::NotFound)?;
    if version_game != game {
        return Err(AppError::BadRequest("version belongs to another game".into()));
    }
    Ok(device)
}

/// The admin continues from version `id` (a choice in a conflict, or loading a version): it
/// becomes the head if the game is still in the state `seen`. Every device follows on its next
/// start.
pub async fn continue_from(state: &AppState, game: &str, id: &str, seen: &SeenState) -> ApiResult<()> {
    continue_on(state, game, id, seen, None).await
}

/// [`continue_from`] where the PC `loading` is told to load the version itself. It does not hear of
/// the new head too: it would load twice, and the second time replace what was played in between.
pub async fn continue_on(
    state: &AppState,
    game: &str,
    id: &str,
    seen: &SeenState,
    loading: Option<&str>,
) -> ApiResult<()> {
    let device = version_of_game(state, game, id).await?;
    let mut tx = state.db.begin().await?;
    move_head_from_seen(&mut tx, game, id, seen).await?;
    tx.commit().await?;
    db::event(&state.db, None, Some(game), EventKind::Resolved).await?;
    state.hub.broadcast_except(
        loading,
        ServerMessage::NewHead {
            game: game.into(),
            version: id.into(),
            device,
        },
    );
    state.mirror_wake.notify_one();
    Ok(())
}

/// Stores a version the server made ("keep both") and makes it the head, if the game is still in
/// the state `seen`; otherwise nothing is stored.
pub async fn insert_as_head(state: &AppState, version: &NewVersion, seen: &SeenState) -> ApiResult<()> {
    let m = &version.meta;
    let mut tx = state.db.begin().await?;
    insert(&mut tx, &state.settings.blobs_dir(), version, false).await?;
    move_head_from_seen(&mut tx, &m.game, &m.id, seen).await?;
    tx.commit().await?;
    db::event(&state.db, None, Some(&m.game), EventKind::KeptBoth).await?;
    state.hub.broadcast_except(
        None,
        ServerMessage::NewHead {
            game: m.game.clone(),
            version: m.id.clone(),
            device: m.device.clone(),
        },
    );
    state.mirror_wake.notify_one();
    Ok(())
}

/// The admin chooses one of the states the conflict chooser showed.
pub async fn resolve(state: &AppState, game: &str, id: &str, seen: &SeenState) -> ApiResult<()> {
    let shown = seen.head.as_deref() == Some(id) || seen.open_branches.iter().any(|b| b == id);
    if !shown {
        return Err(AppError::BadRequest(
            "not one of the states to choose from".into(),
        ));
    }
    continue_from(state, game, id, seen).await
}
