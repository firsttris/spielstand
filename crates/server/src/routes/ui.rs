//! The web UI's API. Everything here needs the admin session; `session` gives one.

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::HeaderMap,
    response::Response,
    routing::{delete, get, patch, post},
};
use chrono::{Duration, Utc};
use rand::RngExt;
use spielstand_protocol::{
    Activity, Device, ErrorCode, EventKind, FileEntry, GameDetail, GameSummary, ImportReport, ImportRequest,
    KeepBothRequest, Overview, PairCode, PairCodeState, ResolveRequest, RestoreRequest, ServerMessage,
    TrashedVersion, VersionPatch,
};

use crate::{
    app::AppState,
    auth::Admin,
    db,
    error::{ApiResult, AppError},
    importer, keep_both, presence, queries, trash, versions,
};

pub fn router() -> Router<AppState> {
    Router::new()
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
        .route("/api/pair-codes/{code}", get(pair_code_state))
        .route("/api/activity", get(activity))
        .route("/api/import", post(import))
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
        windows_command: queries::windows_command(&url, Some(&code)),
        windows_update_command: queries::windows_command(&url, None),
        code,
        expires_at,
    }))
}

async fn pair_code_state(
    State(state): State<AppState>,
    _admin: Admin,
    Path(code): Path<String>,
) -> ApiResult<Json<PairCodeState>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT d.name FROM pair_codes p LEFT JOIN devices d ON d.id = p.device WHERE p.code = ?",
    )
    .bind(&code)
    .fetch_optional(&state.db)
    .await?;
    let (paired,) = row.ok_or(AppError::NotFound)?;
    Ok(Json(PairCodeState { paired }))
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
