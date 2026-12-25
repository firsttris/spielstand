//! Changing the admin's password.

use axum::{Json, Router, extract::State, routing::put};
use axum_extra::extract::CookieJar;
use spielstand_protocol::{ErrorCode, PasswordChange};

use super::session::{check_password, counted_attempt};
use crate::{
    app::AppState,
    auth::{self, Admin, SESSION_COOKIE},
    error::{ApiResult, AppError},
};

pub fn router() -> Router<AppState> {
    Router::new().route("/api/password", put(change))
}

/// Needs the current password: an open browser alone must not be enough to lock the person out.
/// Every other browser has to log in again, as whoever else knew the old password might use one.
async fn change(
    State(state): State<AppState>,
    _admin: Admin,
    jar: CookieJar,
    Json(req): Json<PasswordChange>,
) -> ApiResult<()> {
    check_password(&req.new)?;
    let (old,): (String,) = sqlx::query_as("SELECT password_hash FROM admin WHERE id = 1")
        .fetch_one(&state.db)
        .await?;
    let attempt = counted_attempt(&state)?;
    let checked = old.clone();
    let new = tokio::task::spawn_blocking(move || {
        if !auth::verify_password(&req.current, &checked) {
            return Ok(None);
        }
        attempt.succeeded();
        auth::hash_password(&req.new).map(Some)
    })
    .await??;
    let Some(new) = new else {
        return Err(AppError::refused(
            ErrorCode::PasswordWrong,
            "the current password is wrong",
        ));
    };
    let mut tx = state.db.begin().await?;
    // Changed twice at once: the second one no longer knows the current password.
    let done = sqlx::query("UPDATE admin SET password_hash = ? WHERE id = 1 AND password_hash = ?")
        .bind(new)
        .bind(old)
        .execute(&mut *tx)
        .await?;
    if done.rows_affected() != 1 {
        return Err(AppError::refused(
            ErrorCode::PasswordWrong,
            "the password was just changed",
        ));
    }
    let own = jar.get(SESSION_COOKIE).map(|c| auth::token_hash(c.value()));
    sqlx::query("DELETE FROM sessions WHERE token_hash IS NOT ?")
        .bind(own)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
