//! Cover art for games: a portrait picture per game, fetched once from Steam, kept on disk and
//! served by this server, so the browser never loads anything from a third party.
//!
//! What is known lives in a [`Catalog`]: the Steam ids from the Ludusavi manifest, the covers on
//! disk and the misses (games Steam has no cover for, retried after a month). `SPIELSTAND_COVERS`
//! switches the downloads off; covers already on disk are still shown.

pub mod catalog;
pub mod fetch;
pub mod steam_ids;
pub mod store;
mod worker;

use std::sync::{Arc, RwLock};

pub use catalog::Catalog;
pub use worker::{fetch_due, refresh_ids, run};

/// The catalog, shared between the routes and the worker.
pub type Covers = Arc<RwLock<Catalog>>;

/// Whether the game has a cover to show.
pub fn has_cover(covers: &Covers, game: &str) -> bool {
    covers.read().unwrap().file_of(game).is_some()
}
