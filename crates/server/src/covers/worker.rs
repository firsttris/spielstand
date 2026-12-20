//! The background job: keeps the Steam ids fresh and fetches the covers games still lack, slowly:
//! Steam's first, then SteamGridDB's (`sgdb_worker.rs`).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{catalog, fetch, fetch_sgdb_due, sgdb, steam_ids, store};
use crate::{app::AppState, switch_titles};

/// The manifest is downloaded again after a week, and after a failure not before six hours.
const IDS_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const IDS_RETRY: Duration = Duration::from_secs(6 * 3600);
/// How often new games are looked for.
const ROUND: Duration = Duration::from_secs(5 * 60);
/// Between two requests, and at most this many games per round and source.
pub(super) const PAUSE: Duration = Duration::from_secs(1);
pub(super) const MAX_PER_ROUND: usize = 100;

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub async fn run(state: AppState) {
    if !state.settings.covers {
        return;
    }
    let http = fetch::client();
    let sgdb_http = sgdb::client();
    let ids_file = state.settings.data_dir.join(store::IDS_FILE);
    let mut ids_tried: Option<std::time::Instant> = None;
    loop {
        let retry_ok = ids_tried.is_none_or(|t| t.elapsed() >= IDS_RETRY);
        if retry_ok
            && !state.settings.steam_ids.is_empty()
            && !switch_titles::is_fresh(&ids_file, IDS_MAX_AGE).await
        {
            ids_tried = Some(std::time::Instant::now());
            match refresh_ids(&state).await {
                Ok(n) => tracing::info!("covers: {n} Steam ids"),
                Err(e) => tracing::warn!("covers: Steam ids: {e:#}"),
            }
        }
        match fetch_due(&state, &http).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("covers: {n} fetched"),
            Err(e) => tracing::warn!("covers: {e:#}"),
        }
        match fetch_sgdb_due(&state, &sgdb_http).await {
            Ok(0) => {}
            Ok(n) => tracing::info!("covers: {n} fetched from SteamGridDB"),
            Err(e) => tracing::warn!("covers: SteamGridDB: {e:#}"),
        }
        tokio::select! {
            () = tokio::time::sleep(ROUND) => {}
            () = state.cover_runtime.wake.notified() => {}
        }
    }
}

/// Downloads the manifest from `SPIELSTAND_STEAM_IDS` and keeps its Steam ids.
pub async fn refresh_ids(state: &AppState) -> anyhow::Result<usize> {
    let tmp_dir = state.settings.tmp_dir();
    tokio::fs::create_dir_all(&tmp_dir).await?;
    let download = tempfile::NamedTempFile::new_in(&tmp_dir)?.into_temp_path();
    switch_titles::fetch(&state.settings.steam_ids, &download).await?;
    let file = std::fs::File::open(&download)?;
    let ids = tokio::task::spawn_blocking(move || steam_ids::parse(std::io::BufReader::new(file))).await??;
    anyhow::ensure!(!ids.is_empty(), "no Steam ids in the manifest");
    store::save_ids(&state.settings.data_dir, &ids).await?;
    let n = ids.len();
    state.covers.write().unwrap().steam_ids = ids;
    Ok(n)
}

/// Fetches the covers of the games that lack one; returns how many arrived. A failed request to
/// Steam ends the round (tried again next round); an app without a cover is remembered as a miss.
pub async fn fetch_due(state: &AppState, http: &reqwest::Client) -> anyhow::Result<usize> {
    let games: Vec<(String,)> = sqlx::query_as("SELECT id FROM games")
        .fetch_all(&state.db)
        .await?;
    let due = catalog::due(
        &state.covers.read().unwrap(),
        games.iter().map(|(g,)| g.as_str()),
        now(),
    );
    let data_dir = &state.settings.data_dir;
    let mut fetched = 0;
    for apps in due
        .chunks(fetch::BATCH)
        .take(MAX_PER_ROUND.div_ceil(fetch::BATCH))
    {
        let urls = fetch::locate(http, &state.settings.steam, apps).await?;
        for &app in apps {
            let found = match urls.get(&app) {
                Some(url) => {
                    tokio::time::sleep(PAUSE).await;
                    fetch::download(http, url).await?
                }
                None => None,
            };
            let saved = match found {
                Some(bytes) => store::save_cover(data_dir, app, &bytes).await.ok(),
                None => None,
            };
            let mut catalog = state.covers.write().unwrap();
            match saved {
                Some(file) => {
                    catalog.files.insert(app, file);
                    catalog.misses.remove(&app);
                    fetched += 1;
                }
                None => {
                    catalog.misses.insert(app, now());
                }
            }
        }
        let misses = state.covers.read().unwrap().misses.clone();
        store::save_misses(data_dir, &misses).await?;
    }
    Ok(fetched)
}
