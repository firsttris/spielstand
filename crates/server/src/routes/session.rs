//! Setting the server up, logging in and out. The only part of the web UI's API open to everyone.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    routing::{get, post},
};
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use chrono::{Duration, Utc};
use spielstand_protocol::{ErrorCode, PasswordRequest, SessionInfo};

use crate::{
    app::{AppState, MAX_BODY_UNKNOWN},
    auth::{self, Admin, SESSION_COOKIE, SESSION_DAYS},
    db,
    error::{ApiResult, AppError},
    throttle::{Attempt, Peer},
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/session", get(session))
        .route(
            "/api/setup",
            post(setup).layer(DefaultBodyLimit::max(MAX_BODY_UNKNOWN)),
        )
        .route(
            "/api/login",
            post(login).layer(DefaultBodyLimit::max(MAX_BODY_UNKNOWN)),
        )
        .route("/api/logout", post(logout))
}

async fn has_admin(state: &AppState) -> anyhow::Result<bool> {
    let row: Option<(i64,)> = sqlx::query_as("SELECT id FROM admin")
        .fetch_optional(&state.db)
        .await?;
    Ok(row.is_some())
}

async fn session(State(state): State<AppState>, jar: CookieJar) -> ApiResult<Json<SessionInfo>> {
    let logged_in = match jar.get(SESSION_COOKIE) {
        Some(c) => {
            let row: Option<(String,)> =
                sqlx::query_as("SELECT token_hash FROM sessions WHERE token_hash = ? AND expires_at > ?")
                    .bind(auth::token_hash(c.value()))
                    .bind(db::now())
                    .fetch_optional(&state.db)
                    .await?;
            row.is_some()
        }
        None => false,
    };
    Ok(Json(SessionInfo {
        setup_required: !has_admin(&state).await?,
        logged_in,
    }))
}

/// A session for whoever gave the password of `password_hash`, unless it was changed meanwhile:
/// checking one takes a while, and the change ends only the sessions there are by then.
async fn start_session(state: &AppState, jar: CookieJar, password_hash: &str) -> ApiResult<CookieJar> {
    let token = auth::random_token();
    let started = sqlx::query(
        "INSERT INTO sessions (token_hash, created_at, expires_at)
         SELECT ?, ?, ? FROM admin WHERE id = 1 AND password_hash = ?",
    )
    .bind(auth::token_hash(&token))
    .bind(db::now())
    .bind(db::ts(Utc::now() + Duration::days(SESSION_DAYS)))
    .bind(password_hash)
    .execute(&state.db)
    .await?;
    if started.rows_affected() != 1 {
        return Err(AppError::Unauthorized);
    }
    let cookie = Cookie::build((SESSION_COOKIE, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(state.settings.secure_cookies)
        .max_age(time_days(SESSION_DAYS))
        .build();
    Ok(jar.add(cookie))
}

fn time_days(days: i64) -> time::Duration {
    time::Duration::days(days)
}

pub(super) fn check_password(password: &str) -> ApiResult<()> {
    if password.chars().count() < 8 {
        return Err(AppError::refused(
            ErrorCode::PasswordTooShort,
            "Passwort braucht mindestens 8 Zeichen",
        ));
    }
    Ok(())
}

/// Every password checked or hashed counts from its start: each takes tens of megabytes and a
/// while of a processor.
pub(super) fn counted_attempt(state: &AppState, peer: Peer) -> ApiResult<Attempt> {
    state
        .logins
        .attempt(peer, std::time::Instant::now())
        .ok_or(AppError::TooManyAttempts)
}

async fn setup(
    State(state): State<AppState>,
    peer: Peer,
    jar: CookieJar,
    Json(req): Json<PasswordRequest>,
) -> ApiResult<(CookieJar, Json<SessionInfo>)> {
    let taken = || AppError::refused(ErrorCode::AlreadySetUp, "already set up");
    if has_admin(&state).await? {
        return Err(taken());
    }
    check_password(&req.password)?;
    let attempt = counted_attempt(&state, peer)?;
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&req.password)).await??;
    // Counted only while it was hashed: whoever comes second is refused above from now on.
    attempt.succeeded();
    let inserted = sqlx::query("INSERT OR IGNORE INTO admin (id, password_hash) VALUES (1, ?)")
        .bind(&hash)
        .execute(&state.db)
        .await?;
    if inserted.rows_affected() != 1 {
        return Err(taken());
    }
    let jar = start_session(&state, jar, &hash).await?;
    Ok((
        jar,
        Json(SessionInfo {
            setup_required: false,
            logged_in: true,
        }),
    ))
}

async fn login(
    State(state): State<AppState>,
    peer: Peer,
    jar: CookieJar,
    Json(req): Json<PasswordRequest>,
) -> ApiResult<(CookieJar, Json<SessionInfo>)> {
    let row: Option<(String,)> = sqlx::query_as("SELECT password_hash FROM admin WHERE id = 1")
        .fetch_optional(&state.db)
        .await?;
    let (hash,) = row.ok_or(AppError::Unauthorized)?;
    let attempt = counted_attempt(&state, peer)?;
    // Taken back where it is checked: that runs to its end also when the browser is gone by then.
    let checked = hash.clone();
    let right = tokio::task::spawn_blocking(move || {
        let right = auth::verify_password(&req.password, &checked);
        if right {
            attempt.succeeded();
        }
        right
    })
    .await?;
    if !right {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        return Err(AppError::Unauthorized);
    }
    let jar = start_session(&state, jar, &hash).await?;
    Ok((
        jar,
        Json(SessionInfo {
            setup_required: false,
            logged_in: true,
        }),
    ))
}

async fn logout(State(state): State<AppState>, _admin: Admin, jar: CookieJar) -> ApiResult<CookieJar> {
    if let Some(c) = jar.get(SESSION_COOKIE) {
        sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
            .bind(auth::token_hash(c.value()))
            .execute(&state.db)
            .await?;
    }
    Ok(jar.remove(Cookie::build(SESSION_COOKIE).path("/").build()))
}
