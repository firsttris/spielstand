//! The PC at a glance, for `spielstand-agent status` and what is built on it (the plugin for the
//! Steam Deck's gaming mode). Asks the store and the server only and looks at no disk, so it is
//! quick on a small device.

use chrono::{DateTime, Utc};
use serde::Serialize;
use spielstand_protocol::{HeadSummary, HeadsResponse};

use crate::{
    client::Client,
    config::{AgentConfig, Dirs},
    inspect::open_conflict,
    store::Store,
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub device: String,
    pub server: String,
    /// The server answered; without it nothing is known about conflicts.
    pub online: bool,
    pub games: usize,
    /// Versions that wait for their upload.
    pub pending: i64,
    pub conflicts: Vec<Waiting>,
}

/// A conflict that waits for an answer (`spielstand-agent conflict GAME mine|theirs`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    pub game: String,
    /// The name to show, for a game whose key is not one (a Switch title id).
    pub title: Option<String>,
    /// When this PC's state was saved; unknown if the server could not say.
    pub mine_at: Option<DateTime<Utc>>,
    /// The current state on the server, from another PC.
    pub theirs: HeadSummary,
}

async fn waiting(client: &Client, store: &Store, heads: &HeadsResponse, games: &[String]) -> Vec<Waiting> {
    let mut out = vec![];
    for game in games {
        let base = store.base(game).await.ok().flatten().map(|b| b.version);
        let Some(conflict) = open_conflict(heads, game, base.as_deref()) else {
            continue;
        };
        let mine = client.meta(&conflict.mine).await.ok();
        out.push(Waiting {
            game: game.clone(),
            mine_at: mine.as_ref().map(|m| m.created_at),
            title: mine.and_then(|m| m.title),
            theirs: conflict.theirs,
        });
    }
    out
}

pub async fn overview(dirs: &Dirs) -> anyhow::Result<Overview> {
    let config = AgentConfig::load(dirs)?;
    let store = Store::open(&dirs.db()).await?;
    let client = Client::new(&config.server, &config.token);
    let games = store.tracked_games().await?;
    let heads = client.heads().await.ok();
    let conflicts = match &heads {
        Some(heads) => waiting(&client, &store, heads, &games).await,
        None => vec![],
    };
    Ok(Overview {
        device: config.name,
        server: config.server,
        online: heads.is_some(),
        games: games.len(),
        pending: store.pending_count().await?,
        conflicts,
    })
}
