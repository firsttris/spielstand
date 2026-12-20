//! Cover art for games: a portrait picture per game, fetched once from Steam or, for the games
//! Steam has none for, from SteamGridDB with the person's own key; kept on disk and served by this
//! server, so the browser never loads anything from a third party.
//!
//! What is known lives in a [`Catalog`]: the Steam ids from the Ludusavi manifest, the covers on
//! disk, the choices made by hand and the misses (retried after a month). `SPIELSTAND_COVERS`
//! switches every download off; covers already on disk are still shown.

pub mod catalog;
pub mod choose;
pub mod fetch;
pub mod key;
pub mod matching;
pub mod runtime;
pub mod sgdb;
mod sgdb_worker;
pub mod steam_ids;
pub mod store;
mod worker;

use std::sync::{Arc, RwLock};

pub use catalog::Catalog;
pub use runtime::Runtime;
pub use sgdb_worker::fetch_sgdb_due;
pub use worker::{fetch_due, refresh_ids, run};

use crate::app::AppState;

/// The catalog, shared between the routes and the worker.
pub type Covers = Arc<RwLock<Catalog>>;

/// The game's cover file, which doubles as the tag the browser caches it under.
pub fn cover_of(covers: &Covers, game: &str) -> Option<String> {
    covers.read().unwrap().file_of(game).map(str::to_string)
}

/// Writes a game's own cover and records it with `record`, as one step: nobody removes the file
/// between the two. Returns the file's name and what `record` answered.
pub(crate) async fn keep_game_cover<R>(
    state: &AppState,
    game: &str,
    grid: u64,
    bytes: &[u8],
    record: impl FnOnce(&mut Catalog, String) -> R,
) -> anyhow::Result<(String, R)> {
    let _files = state.cover_runtime.files.lock().await;
    let file = store::save_game_cover(&state.settings.data_dir, game, grid, bytes).await?;
    let recorded = record(&mut state.covers.write().unwrap(), file.clone());
    Ok((file, recorded))
}

/// Removes a game's own cover file, unless a game uses it: the automatic fetch and a choice by
/// hand name the same file when they take the same grid.
pub(crate) async fn remove_unused_cover(state: &AppState, file: &str) {
    let _files = state.cover_runtime.files.lock().await;
    if !state.covers.read().unwrap().uses(file) {
        store::remove_game_cover(&state.settings.data_dir, file).await;
    }
}

/// Writes the games' own covers and misses as they are now, one writer at a time.
pub async fn persist_games(state: &AppState) -> anyhow::Result<()> {
    let _order = state.cover_runtime.persist.lock().await;
    let (games, misses) = {
        let catalog = state.covers.read().unwrap();
        (catalog.games.clone(), catalog.sgdb_misses.clone())
    };
    store::save_games(&state.settings.data_dir, &games, &misses).await
}
