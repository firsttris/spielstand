//! Two kinds of callers: the admin in the browser (session cookie) and agents (device token).

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::{
    extract::FromRequestParts,
    http::{Method, header, request::Parts},
};
use axum_extra::extract::CookieJar;
use rand::Rng;
use sha2::{Digest, Sha256};

use crate::{app::AppState, db, error::AppError, presence};

pub const SESSION_COOKIE: &str = "spielstand_session";
/// Browsers can't add custom headers to cross-site requests without CORS, so this blocks CSRF.
pub const CSRF_HEADER: &str = "x-spielstand-csrf";
pub const SESSION_DAYS: i64 = 30;

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    // A random salt from the operating system
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("{e}"))
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false)
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Ends what the old password gave access to: every session but `own` (a token's hash), and the
/// pairing codes nobody used yet. Paired devices stay.
pub async fn end_access(conn: &mut sqlx::SqliteConnection, own: Option<&str>) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash IS NOT ?")
        .bind(own)
        .execute(&mut *conn)
        .await?;
    sqlx::query("DELETE FROM pair_codes WHERE used_at IS NULL")
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Sets the password without knowing the old one: for who has the server's command line.
pub async fn reset_password(db: &db::Db, password: &str) -> anyhow::Result<()> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "INSERT INTO admin (id, password_hash) VALUES (1, ?)
         ON CONFLICT (id) DO UPDATE SET password_hash = excluded.password_hash",
    )
    .bind(hash_password(password)?)
    .execute(&mut *tx)
    .await?;
    end_access(&mut tx, None).await?;
    tx.commit().await?;
    Ok(())
}

/// The browser session of the one admin.
pub struct Admin;

impl FromRequestParts<AppState> for Admin {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let mutating = !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
        if mutating && !parts.headers.contains_key(CSRF_HEADER) {
            return Err(AppError::Unauthorized);
        }
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar
            .get(SESSION_COOKIE)
            .map(|c| c.value().to_string())
            .ok_or(AppError::Unauthorized)?;
        let valid: Option<(String,)> =
            sqlx::query_as("SELECT token_hash FROM sessions WHERE token_hash = ? AND expires_at > ?")
                .bind(token_hash(&token))
                .bind(db::now())
                .fetch_optional(&state.db)
                .await?;
        valid.map(|_| Admin).ok_or(AppError::Unauthorized)
    }
}

/// An agent, identified by its device token.
pub struct Agent {
    pub device_id: String,
    pub name: String,
}

/// Whether the last note is fresh enough (`presence::note_every`). A time ahead of the clock is
/// from before the clock was set right.
fn noted_just_now(last_seen: Option<&str>, every: std::time::Duration) -> bool {
    last_seen
        .and_then(|seen| (chrono::Utc::now() - db::parse(seen)).to_std().ok())
        .is_some_and(|ago| ago < every)
}

pub async fn agent_from_token(state: &AppState, token: &str) -> Result<Agent, AppError> {
    let row: Option<(String, String, Option<String>)> =
        sqlx::query_as("SELECT id, name, last_seen FROM devices WHERE token_hash = ? AND removed_at IS NULL")
            .bind(token_hash(token))
            .fetch_optional(&state.db)
            .await?;
    let (device_id, name, last_seen) = row.ok_or(AppError::Unauthorized)?;
    if !presence::is_current(state, &device_id, last_seen.as_deref()) {
        state.hub.note_return(&device_id);
    }
    if !noted_just_now(last_seen.as_deref(), presence::note_every(state)) {
        sqlx::query("UPDATE devices SET last_seen = ? WHERE id = ?")
            .bind(db::now())
            .bind(&device_id)
            .execute(&state.db)
            .await?;
    }
    Ok(Agent { device_id, name })
}

impl FromRequestParts<AppState> for Agent {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(AppError::Unauthorized)?;
        agent_from_token(state, token).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_verify() {
        let hash = hash_password("hunter22").unwrap();
        assert!(verify_password("hunter22", &hash));
        assert!(!verify_password("wrong", &hash));
    }
}
