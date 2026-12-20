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

/// Writes the games' own covers and misses as they are now, one writer at a time.
pub async fn persist_games(state: &AppState) -> anyhow::Result<()> {
    let _order = state.cover_runtime.persist.lock().await;
    let (games, misses) = {
        let catalog = state.covers.read().unwrap();
        (catalog.games.clone(), catalog.sgdb_misses.clone())
    };
    store::save_games(&state.settings.data_dir, &games, &misses).await
}
