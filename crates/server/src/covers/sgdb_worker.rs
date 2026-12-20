//! The automatic fetch from SteamGridDB, for the games Steam has no cover for: by Steam id where
//! the game has one, else by its name when exactly one game on SteamGridDB has that name. As slow
//! and bounded as Steam's: a pause before every request, at most 100 games a round, misses tried
//! again after a month, a refused key stops it until the key changes.

use std::{collections::BTreeMap, sync::atomic::Ordering};

use spielstand_core::switch_title_id;

use super::{
    catalog::{self, Wanted},
    fetch, key, matching, persist_games,
    sgdb::{self, Filter, GameRef, Grid, Outcome},
    store,
    worker::{MAX_PER_ROUND, PAUSE, now},
};
use crate::{app::AppState, queries, switch_titles};

/// Every game with the name to search SteamGridDB for: the title an agent reported, a Switch
/// title's name, else the game's id, which is its name. A Switch title id is never searched.
async fn search_names(state: &AppState) -> anyhow::Result<Vec<(String, Option<String>)>> {
    let games: Vec<(String,)> = sqlx::query_as("SELECT id FROM games")
        .fetch_all(&state.db)
        .await?;
    let titles: BTreeMap<String, String> = queries::titles(state).await?;
    Ok(games
        .into_iter()
        .map(|(game,)| {
            let name = titles
                .get(&game)
                .cloned()
                .or_else(|| switch_titles::name_of(&state.switch_titles, &game))
                .or_else(|| switch_title_id(&game).is_none().then(|| game.clone()));
            (game, name)
        })
        .collect())
}

/// Fetches SteamGridDB covers for the games that are due; returns how many arrived. Without a
/// key, or with one SteamGridDB refused, nothing is asked. A failure that may pass (network, 429,
/// 5xx) ends the round; what was learned until then is kept.
pub async fn fetch_sgdb_due(state: &AppState, http: &reqwest::Client) -> anyhow::Result<usize> {
    let Some(key) = key::current(state).await? else {
        return Ok(0);
    };
    if state.cover_runtime.rejected.load(Ordering::SeqCst) {
        return Ok(0);
    }
    let names = search_names(state).await?;
    let due = catalog::due_sgdb(
        &state.covers.read().unwrap(),
        names.iter().map(|(g, n)| (g.as_str(), n.as_deref())),
        now(),
    );
    let mut fetched = 0;
    let result = async {
        for wanted in due.iter().take(MAX_PER_ROUND) {
            match fetch_one(state, http, &key, wanted).await? {
                Outcome::Found(true) => fetched += 1,
                Outcome::Found(false) => {}
                Outcome::Missing => {
                    let mut catalog = state.covers.write().unwrap();
                    catalog.sgdb_misses.insert(wanted.game.clone(), now());
                }
                Outcome::KeyRejected => {
                    tracing::warn!("covers: SteamGridDB refused the API key");
                    state.cover_runtime.rejected.store(true, Ordering::SeqCst);
                    break;
                }
            }
        }
        anyhow::Ok(())
    }
    .await;
    persist_games(state).await?;
    result.map(|()| fetched)
}

/// One game: its cover found, downloaded and kept (`Found(true)`, or `Found(false)` when the
/// person chose meanwhile), or a miss.
async fn fetch_one(
    state: &AppState,
    http: &reqwest::Client,
    key: &key::ApiKey,
    wanted: &Wanted,
) -> anyhow::Result<Outcome<bool>> {
    let grid = match find(state, http, key, wanted).await? {
        Outcome::Found(grid) => grid,
        Outcome::Missing => return Ok(Outcome::Missing),
        Outcome::KeyRejected => return Ok(Outcome::KeyRejected),
    };
    tokio::time::sleep(PAUSE).await;
    let Some(bytes) = fetch::download(http, &grid.url).await? else {
        return Ok(Outcome::Missing);
    };
    let data_dir = &state.settings.data_dir;
    let Ok(file) = store::save_game_cover(data_dir, &wanted.game, grid.id, &bytes).await else {
        return Ok(Outcome::Missing);
    };
    let kept = state.covers.write().unwrap().found(&wanted.game, file.clone());
    if !kept {
        store::remove_game_cover(data_dir, &file).await;
    }
    Ok(Outcome::Found(kept))
}

/// The best cover SteamGridDB has for the game: by Steam id first, then by an unambiguous name.
async fn find(
    state: &AppState,
    http: &reqwest::Client,
    key: &key::ApiKey,
    wanted: &Wanted,
) -> anyhow::Result<Outcome<Grid>> {
    let source = &state.settings.steamgriddb;
    if let Some(app) = wanted.steam {
        tokio::time::sleep(PAUSE).await;
        match first(sgdb::grids(http, source, key, GameRef::Steam(app), Filter::Automatic).await?) {
            Outcome::Missing => {}
            found => return Ok(found),
        }
    }
    let Some(name) = &wanted.name else {
        return Ok(Outcome::Missing);
    };
    tokio::time::sleep(PAUSE).await;
    let hits = match sgdb::search(http, source, key, name).await? {
        Outcome::Found(hits) => hits,
        Outcome::Missing => return Ok(Outcome::Missing),
        Outcome::KeyRejected => return Ok(Outcome::KeyRejected),
    };
    let Some(hit) = matching::unambiguous(name, &hits) else {
        return Ok(Outcome::Missing);
    };
    tokio::time::sleep(PAUSE).await;
    Ok(first(
        sgdb::grids(http, source, key, GameRef::Sgdb(hit.id), Filter::Automatic).await?,
    ))
}

/// SteamGridDB lists the best-rated cover first; an empty list is a miss.
fn first(grids: Outcome<Vec<Grid>>) -> Outcome<Grid> {
    match grids {
        Outcome::Found(grids) => grids.into_iter().next().map_or(Outcome::Missing, Outcome::Found),
        Outcome::Missing => Outcome::Missing,
        Outcome::KeyRejected => Outcome::KeyRejected,
    }
}
