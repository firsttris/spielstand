//! What a person calls a device.

use spielstand_protocol::ErrorCode;

use crate::{
    app::AppState,
    error::{ApiResult, AppError},
};

const LONGEST_NAME: usize = 60;

/// Gives a device another name. Two devices never share one: every page tells them apart by it.
pub async fn rename(state: &AppState, id: &str, name: &str) -> ApiResult<()> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > LONGEST_NAME {
        return Err(AppError::BadRequest(format!(
            "a device's name has 1 to {LONGEST_NAME} characters"
        )));
    }
    let mut tx = state.db.begin().await?;
    let taken: Option<(String,)> =
        sqlx::query_as("SELECT id FROM devices WHERE name = ? AND id <> ? AND removed_at IS NULL")
            .bind(name)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if taken.is_some() {
        return Err(AppError::refused(
            ErrorCode::DeviceNameTaken,
            "another device has this name",
        ));
    }
    let done = sqlx::query("UPDATE devices SET name = ? WHERE id = ? AND removed_at IS NULL")
        .bind(name)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() != 1 {
        return Err(AppError::NotFound);
    }
    tx.commit().await?;
    state.mirror_wake.notify_one();
    Ok(())
}
