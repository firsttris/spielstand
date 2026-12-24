//! The web UI's API. Everything but session, setup and login needs the admin session.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::HeaderMap,
    response::Response,
    routing::{delete, get, patch, post},
};
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use chrono::{Duration, Utc};
use rand::RngExt;
use spielstand_protocol::{
    Activity, Device, FileEntry, GameDetail, GameSummary, ImportReport, ImportRequest, KeepBothRequest,
    Overview, PairCode, PasswordRequest, ResolveRequest, RestoreRequest, ServerMessage, SessionInfo,
    TrashedVersion, VersionPatch,
};
use spielstand_protocol::{ErrorCode, EventKind};

use crate::{
    app::{AppState, MAX_BODY_UNKNOWN},
    auth::{self, Admin, SESSION_COOKIE, SESSION_DAYS},
    db,
    error::{ApiResult, AppError},
    importer, keep_both, presence, queries,
    throttle::Attempt,
    trash, versions,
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
        .route("/api/overview", get(overview))
        .route("/api/games", get(games))
        .route("/api/games/{game}", get(game))
        .route("/api/games/{game}/trash", get(trashed))
        .route("/api/games/{game}/restore", post(restore))
        .route("/api/games/{game}/resolve", post(resolve))
        .route("/api/games/{game}/keep-both", post(keep_both))
        .route("/api/games/{game}/backup", post(backup))
        .route("/api/versions/{id}", patch(patch_version))
        .route("/api/versions/{id}/files", get(version_files))
        .route("/api/versions/{id}/download", get(download))
        .route("/api/devices", get(devices))
        .route("/api/devices/{id}", delete(remove_device))
        .route("/api/devices/{id}/update", post(update_device))
        .route("/api/pair-codes", post(pair_code))
        .route("/api/activity", get(activity))
        .route("/api/import", post(import))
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

async fn start_session(state: &AppState, jar: CookieJar) -> ApiResult<CookieJar> {
    let token = auth::random_token();
    sqlx::query("INSERT INTO sessions (token_hash, created_at, expires_at) VALUES (?, ?, ?)")
        .bind(auth::token_hash(&token))
        .bind(db::now())
        .bind(db::ts(Utc::now() + Duration::days(SESSION_DAYS)))
        .execute(&state.db)
        .await?;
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
pub(super) fn counted_attempt(state: &AppState) -> ApiResult<Attempt> {
    state
        .logins
        .attempt(std::time::Instant::now())
        .ok_or(AppError::TooManyAttempts)
}

async fn setup(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(req): Json<PasswordRequest>,
) -> ApiResult<(CookieJar, Json<SessionInfo>)> {
    let taken = || AppError::refused(ErrorCode::AlreadySetUp, "already set up");
    if has_admin(&state).await? {
        return Err(taken());
    }
    check_password(&req.password)?;
    let attempt = counted_attempt(&state)?;
    let hash = tokio::task::spawn_blocking(move || auth::hash_password(&req.password)).await??;
    // Counted only while it was hashed: whoever comes second is refused above from now on.
    attempt.succeeded();
    let inserted = sqlx::query("INSERT OR IGNORE INTO admin (id, password_hash) VALUES (1, ?)")
        .bind(hash)
        .execute(&state.db)
        .await?;
    if inserted.rows_affected() != 1 {
        return Err(taken());
    }
    let jar = start_session(&state, jar).await?;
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
    jar: CookieJar,
    Json(req): Json<PasswordRequest>,
) -> ApiResult<(CookieJar, Json<SessionInfo>)> {
    let row: Option<(String,)> = sqlx::query_as("SELECT password_hash FROM admin WHERE id = 1")
        .fetch_optional(&state.db)
        .await?;
    let (hash,) = row.ok_or(AppError::Unauthorized)?;
    let attempt = counted_attempt(&state)?;
    // Taken back where it is checked: that runs to its end also when the browser is gone by then.
    let right = tokio::task::spawn_blocking(move || {
        let right = auth::verify_password(&req.password, &hash);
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
    let jar = start_session(&state, jar).await?;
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

async fn overview(
    State(state): State<AppState>,
    _admin: Admin,
    headers: HeaderMap,
) -> ApiResult<Json<Overview>> {
    Ok(Json(
        queries::overview(&state, &server_url(&state, &headers)).await?,
    ))
}

async fn games(State(state): State<AppState>, _admin: Admin) -> ApiResult<Json<Vec<GameSummary>>> {
    Ok(Json(queries::games(&state).await?))
}

async fn game(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
) -> ApiResult<Json<GameDetail>> {
    queries::game(&state, &game)
        .await?
        .map(Json)
        .ok_or(AppError::NotFound)
}

async fn trashed(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
) -> ApiResult<Json<Vec<TrashedVersion>>> {
    Ok(Json(trash::of_game(&state, &game).await?))
}

async fn restore(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
    Json(req): Json<RestoreRequest>,
) -> ApiResult<()> {
    let meta = versions::meta(&state.db, &req.version)
        .await?
        .ok_or(AppError::NotFound)?;
    if meta.game != game {
        return Err(AppError::BadRequest("version belongs to another game".into()));
    }
    if !state.hub.is_online(&req.device) {
        return Err(AppError::device_offline());
    }
    // Before the head moves: the PC would load nothing, and what it plays now would end up next to
    // the new head as a conflict.
    if presence::plays(&state, &req.device, &game).await? {
        return Err(AppError::refused(
            ErrorCode::DevicePlaying,
            "the game is running on the device",
        ));
    }
    // Loading a version means continuing from it, so it becomes the current state in both modes:
    // the device's next upload builds on it and must not turn into a conflict. In sync mode the
    // other devices follow (their states are kept as versions first); in backup mode nothing is
    // written to them, only the chosen device is touched.
    // The head moves only from the state the page showed: a version a PC uploaded meanwhile
    // must not be superseded unseen (the PC would load over it next).
    if versions::head_of(&state.db, &game).await?.as_deref() != Some(req.version.as_str()) {
        versions::continue_on(&state, &game, &req.version, &req.seen, Some(&req.device)).await?;
    }
    let sent = state.hub.send(
        &req.device,
        ServerMessage::Restore {
            game: game.clone(),
            version: req.version,
        },
    );
    if !sent {
        return Err(AppError::device_offline());
    }
    db::event(
        &state.db,
        Some(&req.device),
        Some(&game),
        EventKind::RestoreRequested,
    )
    .await?;
    Ok(())
}

async fn resolve(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
    Json(req): Json<ResolveRequest>,
) -> ApiResult<()> {
    versions::resolve(&state, &game, &req.version, &req.seen).await
}

async fn keep_both(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
    Json(req): Json<KeepBothRequest>,
) -> ApiResult<()> {
    keep_both::keep_both(&state, &game, &req.seen).await.map(|_| ())
}

#[derive(serde::Deserialize)]
struct BackupRequest {
    device: String,
}

async fn backup(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
    Json(req): Json<BackupRequest>,
) -> ApiResult<()> {
    if !state.hub.send(&req.device, ServerMessage::BackUp { game }) {
        return Err(AppError::device_offline());
    }
    Ok(())
}

async fn patch_version(
    State(state): State<AppState>,
    _admin: Admin,
    Path(id): Path<String>,
    Json(req): Json<VersionPatch>,
) -> ApiResult<()> {
    if let Some(pinned) = req.pinned {
        // Gone for good between the page and the click: said, as nothing is kept.
        if !trash::set_pinned(&state, &id, pinned).await? {
            return Err(AppError::NotFound);
        }
    }
    if let Some(label) = req.label {
        let label = Some(label.trim().to_string()).filter(|l| !l.is_empty());
        sqlx::query("UPDATE versions SET label = ? WHERE id = ?")
            .bind(label)
            .bind(&id)
            .execute(&state.db)
            .await?;
    }
    state.mirror_wake.notify_one();
    Ok(())
}

async fn version_files(
    State(state): State<AppState>,
    _admin: Admin,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<FileEntry>>> {
    let meta = versions::meta(&state.db, &id).await?.ok_or(AppError::NotFound)?;
    Ok(Json(meta.files))
}

async fn download(
    State(state): State<AppState>,
    _admin: Admin,
    Path(id): Path<String>,
) -> ApiResult<Response> {
    super::agent::blob_response(&state, &id).await
}

async fn devices(State(state): State<AppState>, _admin: Admin) -> ApiResult<Json<Vec<Device>>> {
    Ok(Json(queries::devices(&state).await?))
}

/// The device keeps its history; its token stops working and its live connection ends.
async fn remove_device(
    State(state): State<AppState>,
    _admin: Admin,
    Path(id): Path<String>,
) -> ApiResult<()> {
    sqlx::query("UPDATE devices SET removed_at = ?, token_hash = NULL WHERE id = ?")
        .bind(db::now())
        .bind(&id)
        .execute(&state.db)
        .await?;
    state.hub.close(&id);
    state.mirror_wake.notify_one();
    db::event(&state.db, Some(&id), None, EventKind::Removed).await?;
    Ok(())
}

pub fn server_url(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(url) = &state.settings.public_url {
        return url.trim_end_matches('/').to_string();
    }
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("localhost:8467");
    let scheme = headers
        .get("x-forwarded-proto")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("http");
    format!("{scheme}://{host}")
}

fn new_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = rand::rng();
    let mut pick = || ALPHABET[rng.random_range(0..ALPHABET.len())] as char;
    format!("{}{}{}-{}{}{}", pick(), pick(), pick(), pick(), pick(), pick())
}

/// Asks a connected agent to update itself to the server's version.
async fn update_device(
    State(state): State<AppState>,
    _admin: Admin,
    Path(id): Path<String>,
) -> ApiResult<()> {
    if !state.hub.send(&id, ServerMessage::Update) {
        return Err(AppError::device_offline());
    }
    Ok(())
}

async fn pair_code(
    State(state): State<AppState>,
    _admin: Admin,
    headers: HeaderMap,
) -> ApiResult<Json<PairCode>> {
    let code = new_code();
    let expires_at = Utc::now() + Duration::minutes(15);
    sqlx::query("INSERT INTO pair_codes (code, created_at, expires_at) VALUES (?, ?, ?)")
        .bind(&code)
        .bind(db::now())
        .bind(db::ts(expires_at))
        .execute(&state.db)
        .await?;
    let url = server_url(&state, &headers);
    Ok(Json(PairCode {
        command: format!("curl -fsSL {url}/install.sh | sh -s -- {code}"),
        update_command: queries::update_command(&url),
        code,
        expires_at,
    }))
}

#[derive(serde::Deserialize)]
struct ActivityQuery {
    limit: Option<i64>,
}

async fn activity(
    State(state): State<AppState>,
    _admin: Admin,
    Query(q): Query<ActivityQuery>,
) -> ApiResult<Json<Vec<Activity>>> {
    Ok(Json(
        queries::activity(&state, q.limit.unwrap_or(50).clamp(1, 500)).await?,
    ))
}

async fn import(
    State(state): State<AppState>,
    _admin: Admin,
    Json(req): Json<ImportRequest>,
) -> ApiResult<Json<ImportReport>> {
    Ok(Json(importer::import_source(&state, &req.source).await?))
}
