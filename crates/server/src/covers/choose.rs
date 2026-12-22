//! Choosing a cover by hand: the picker searches SteamGridDB through this server, lists a game's
//! covers, shows their thumbnails from here, and keeps the one chosen. A choice (or removing the
//! cover) is never replaced by the automatic fetch; "automatic" hands the game back to it.

use std::sync::atomic::Ordering;

use spielstand_protocol::{CoverChoice, CoverGameHit, CoverOption, ErrorCode};

use super::{
    Catalog, fetch, keep_game_cover, key, persist_games, remove_unused_cover,
    sgdb::{self, Filter, GameRef, Outcome},
    store,
};
use crate::{app::AppState, error::AppError};

fn unreachable() -> AppError {
    AppError::refused(ErrorCode::CoverSourceUnreachable, "SteamGridDB cannot be reached")
}

/// The key, if covers are fetched at all and one is set.
async fn usable_key(state: &AppState) -> Result<key::ApiKey, AppError> {
    if !state.settings.covers {
        return Err(AppError::refused(
            ErrorCode::CoversOff,
            "covers are switched off (SPIELSTAND_COVERS)",
        ));
    }
    key::current(state)
        .await?
        .ok_or_else(|| AppError::refused(ErrorCode::CoverKeyMissing, "no SteamGridDB API key"))
}

/// An answer for the picker: found, or why not in words the web UI shows.
fn found<T>(state: &AppState, outcome: anyhow::Result<Outcome<T>>) -> Result<Option<T>, AppError> {
    match outcome {
        Ok(Outcome::Found(t)) => {
            state.cover_runtime.rejected.store(false, Ordering::SeqCst);
            Ok(Some(t))
        }
        Ok(Outcome::Missing) => Ok(None),
        Ok(Outcome::KeyRejected) => {
            state.cover_runtime.rejected.store(true, Ordering::SeqCst);
            Err(AppError::refused(
                ErrorCode::CoverKeyRefused,
                "SteamGridDB refused the API key",
            ))
        }
        Err(e) => {
            tracing::warn!("covers: SteamGridDB: {e:#}");
            Err(unreachable())
        }
    }
}

pub async fn search(state: &AppState, name: &str) -> Result<Vec<CoverGameHit>, AppError> {
    let key = usable_key(state).await?;
    if name.trim().is_empty() {
        return Ok(Vec::new());
    }
    let source = &state.settings.steamgriddb;
    let hits = found(
        state,
        sgdb::search(&sgdb::client(), source, &key, name.trim()).await,
    )?;
    Ok(hits
        .unwrap_or_default()
        .into_iter()
        .map(|h| CoverGameHit {
            id: h.id,
            name: h.name,
            year: h.release_date.and_then(year_of),
            verified: h.verified,
        })
        .collect())
}

fn year_of(seconds: i64) -> Option<i32> {
    use chrono::Datelike;
    chrono::DateTime::from_timestamp(seconds, 0).map(|t| t.year())
}

/// The covers of one SteamGridDB game; remembered so their thumbnails and the choice can name
/// them by id alone.
pub async fn options(state: &AppState, sgdb_game: u64) -> Result<Vec<CoverOption>, AppError> {
    let key = usable_key(state).await?;
    let source = &state.settings.steamgriddb;
    let grids = sgdb::grids(
        &sgdb::client(),
        source,
        &key,
        GameRef::Sgdb(sgdb_game),
        Filter::Picker,
    )
    .await;
    let grids = found(state, grids)?.unwrap_or_default();
    state.cover_runtime.remember(&grids);
    Ok(grids
        .into_iter()
        .map(|g| CoverOption {
            id: g.id,
            width: g.width,
            height: g.height,
        })
        .collect())
}

/// Downloads a listed grid's picture (`thumb`: its thumbnail); only pictures the browser can
/// show and within the size limit.
async fn picture(state: &AppState, grid: u64, thumb: bool) -> Result<(Vec<u8>, &'static str), AppError> {
    if !state.settings.covers {
        return Err(AppError::NotFound);
    }
    let grid = state.cover_runtime.grid(grid).ok_or(AppError::NotFound)?;
    let url = if thumb { &grid.thumb } else { &grid.url };
    let bytes = fetch::download(&sgdb::client(), url)
        .await
        .map_err(|e| {
            tracing::warn!("covers: SteamGridDB picture: {e:#}");
            unreachable()
        })?
        .ok_or(AppError::NotFound)?;
    let ext = store::sniff(&bytes).ok_or(AppError::NotFound)?;
    Ok((bytes, ext))
}

pub async fn thumbnail(state: &AppState, grid: u64) -> Result<(Vec<u8>, &'static str), AppError> {
    picture(state, grid, true).await
}

/// Carries out the person's choice for a game the server knows.
pub async fn choose(state: &AppState, game: &str, choice: CoverChoice) -> Result<(), AppError> {
    let known: Option<(String,)> = sqlx::query_as("SELECT id FROM games WHERE id = ?")
        .bind(game)
        .fetch_optional(&state.db)
        .await?;
    known.ok_or(AppError::NotFound)?;
    let unused = match choice {
        CoverChoice::Grid { grid } => {
            let (bytes, _) = picture(state, grid, false).await?;
            let record = |catalog: &mut Catalog, file| catalog.choose(game, Some(file));
            keep_game_cover(state, game, grid, &bytes, record).await?.1
        }
        CoverChoice::None => state.covers.write().unwrap().choose(game, None),
        CoverChoice::Automatic => {
            let unused = state.covers.write().unwrap().automatic(game);
            state.cover_runtime.wake.notify_one();
            unused
        }
    };
    persist_games(state).await?;
    if let Some(file) = unused {
        remove_unused_cover(state, &file).await;
    }
    Ok(())
}
