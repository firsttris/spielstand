//! The web UI's covers: a game's picture from the server's own cache, the SteamGridDB key, and
//! the picker. Everything goes through this server; the browser never asks a third party.

use std::sync::atomic::Ordering;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::header,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use spielstand_protocol::{
    CoverChoice, CoverGameHit, CoverKeyState, CoverOption, ErrorCode, SteamGridDbKey, SteamGridDbStatus,
};

use crate::{
    app::AppState,
    auth::Admin,
    covers::{choose, key, store},
    error::{ApiResult, AppError},
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/games/{game}/cover", get(cover).put(choose_cover))
        .route("/api/covers/search", get(search))
        .route("/api/covers/games/{id}/options", get(options))
        .route("/api/covers/thumbs/{grid}", get(thumbnail))
        .route(
            "/api/settings/steamgriddb",
            get(status).put(save_key).delete(remove_key),
        )
}

/// A picture as the browser gets it: its own type, cached privately, never run as a page.
fn picture(bytes: Vec<u8>, content_type: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "private, max-age=86400"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; sandbox",
            ),
        ],
        bytes,
    )
        .into_response()
}

/// The game's cover from the server's own cache. The page asks with `?v=<tag>`, so a new
/// picture is not hidden behind the cached one.
async fn cover(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
) -> ApiResult<Response> {
    let file = crate::covers::cover_of(&state.covers, &game).ok_or(AppError::NotFound)?;
    let path = store::covers_dir(&state.settings.data_dir).join(&file);
    let bytes = tokio::fs::read(path).await.map_err(|_| AppError::NotFound)?;
    Ok(picture(bytes, store::content_type(&file)))
}

async fn choose_cover(
    State(state): State<AppState>,
    _admin: Admin,
    Path(game): Path<String>,
    Json(choice): Json<CoverChoice>,
) -> ApiResult<()> {
    choose::choose(&state, &game, choice).await
}

#[derive(Deserialize)]
struct SearchQuery {
    q: String,
}

async fn search(
    State(state): State<AppState>,
    _admin: Admin,
    Query(query): Query<SearchQuery>,
) -> ApiResult<Json<Vec<CoverGameHit>>> {
    Ok(Json(choose::search(&state, &query.q).await?))
}

async fn options(
    State(state): State<AppState>,
    _admin: Admin,
    Path(id): Path<u64>,
) -> ApiResult<Json<Vec<CoverOption>>> {
    Ok(Json(choose::options(&state, id).await?))
}

async fn thumbnail(
    State(state): State<AppState>,
    _admin: Admin,
    Path(grid): Path<u64>,
) -> ApiResult<Response> {
    let (bytes, ext) = choose::thumbnail(&state, grid).await?;
    Ok(picture(bytes, store::content_type(&format!("thumb.{ext}"))))
}

async fn status(State(state): State<AppState>, _admin: Admin) -> ApiResult<Json<SteamGridDbStatus>> {
    Ok(Json(SteamGridDbStatus {
        key: key::status(&state).await?,
        enabled: state.settings.covers,
        rejected: state.cover_runtime.rejected.load(Ordering::SeqCst),
    }))
}

/// A key set in the environment is changed only there.
async fn editable(state: &AppState) -> ApiResult<()> {
    match key::status(state).await? {
        CoverKeyState::Environment => Err(AppError::refused(
            ErrorCode::CoverKeyFromEnvironment,
            "the key is set by SPIELSTAND_STEAMGRIDDB_KEY",
        )),
        _ => Ok(()),
    }
}

/// After the key changed: nothing refused yet, and covers come soon.
fn key_changed(state: &AppState) {
    state.cover_runtime.rejected.store(false, Ordering::SeqCst);
    state.cover_runtime.wake.notify_one();
}

async fn save_key(
    State(state): State<AppState>,
    admin: Admin,
    Json(req): Json<SteamGridDbKey>,
) -> ApiResult<Json<SteamGridDbStatus>> {
    editable(&state).await?;
    let new: key::ApiKey = req
        .key
        .parse()
        .map_err(|e: String| AppError::refused(ErrorCode::CoverKeyMalformed, e))?;
    key::save(&state, &new).await?;
    key_changed(&state);
    status(State(state), admin).await
}

async fn remove_key(State(state): State<AppState>, admin: Admin) -> ApiResult<Json<SteamGridDbStatus>> {
    editable(&state).await?;
    key::remove(&state).await?;
    key_changed(&state);
    status(State(state), admin).await
}
