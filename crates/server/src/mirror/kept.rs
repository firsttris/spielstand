//! Earlier lists of current states, `_state/heads-<time>-<hash>.json`, and earlier settings,
//! `_state/settings-<time>-<hash>.json`. A server from an old backup
//! names older states than its mirror does. It may, the mirror is its own; but which state was the
//! current one is written nowhere else, so that list is kept before it is replaced.

use std::collections::BTreeSet;

use chrono::Utc;
use serde::Serialize;
use spielstand_core::{ancestry, pack};

use super::{
    Remote,
    state::{self, DIR, Heads},
};
use crate::{app::AppState, conflicts};

/// How many lists stay; the oldest go first.
const KEPT: usize = 20;

pub const SETTINGS: &str = "settings";
const HEADS: &str = "heads";

/// The kept files of a `kind` among `files`, oldest first: their names begin with the time.
fn of_kind<'a>(files: &'a [String], kind: &str) -> Vec<&'a String> {
    let start = format!("{DIR}/{kind}-");
    let mut lists: Vec<&String> = files
        .iter()
        .filter(|f| f.starts_with(&start) && f.ends_with(".json"))
        .collect();
    lists.sort();
    lists
}

/// Keeps `before` if `after` replaces a current state this server does not know. The same list
/// is kept once, however often a round is cut off before it is replaced.
pub async fn keep_unknown(
    state: &AppState,
    remote: &dyn Remote,
    before: &Heads,
    after: &Heads,
) -> anyhow::Result<()> {
    let replaced: Vec<&String> = before
        .iter()
        .filter(|(game, id)| after.get(*game) != Some(*id))
        .map(|(_, id)| id)
        .collect();
    let (known,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM json_each(?) WHERE value IN (SELECT id FROM versions)")
            .bind(serde_json::to_string(&replaced)?)
            .fetch_one(&state.db)
            .await?;
    if known == replaced.len() as i64 {
        return Ok(());
    }
    keep(state, remote, HEADS, before).await
}

/// Keeps `before` in a file of its own, once, and removes the oldest of its `kind`.
pub async fn keep(
    state: &AppState,
    remote: &dyn Remote,
    kind: &str,
    before: &impl Serialize,
) -> anyhow::Result<()> {
    let hash = pack::sha256_hex(&serde_json::to_vec(before)?);
    let same = format!("-{}.json", &hash[..12]);
    let files = remote.list_dir(DIR).await?;
    let kept = of_kind(&files, kind);
    if kept.iter().any(|f| f.ends_with(&same)) {
        return Ok(());
    }
    let name = format!("{DIR}/{kind}-{}{same}", Utc::now().format("%Y%m%dT%H%M%S%3fZ"));
    state::put_json(state, remote, before, &name).await?;
    for old in kept.iter().take((kept.len() + 1).saturating_sub(KEPT)) {
        if let Err(e) = remote.delete(old).await {
            tracing::warn!("mirror: {old} was not removed: {e:#}");
        }
    }
    Ok(())
}

/// For a person after a restore: the settings a server from an old backup replaced, newest first.
pub async fn earlier_settings(remote: &dyn Remote) -> anyhow::Result<Vec<String>> {
    let files = remote.list_dir(DIR).await?;
    Ok(of_kind(&files, SETTINGS).into_iter().rev().cloned().collect())
}

/// For a person after a restore: the current states only a kept list names, newest list first.
/// One the game's current state grew from was moved on from, and is no news.
pub async fn earlier_states(state: &AppState, remote: &dyn Remote) -> anyhow::Result<Vec<String>> {
    let heads: Heads = sqlx::query_as("SELECT id, head FROM games WHERE head IS NOT NULL")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .collect();
    // Of a removed version only its place in the history is left: it cannot be loaded.
    let loadable: BTreeSet<String> = sqlx::query_as("SELECT id FROM versions WHERE deleted_at IS NULL")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|(id,)| id)
        .collect();
    let files = remote.list_dir(DIR).await?;
    let (mut seen, mut lines) = (BTreeSet::new(), vec![]);
    for list in of_kind(&files, HEADS).into_iter().rev() {
        let kept: Heads = state::get_json(state, remote, &files, list, &mut vec![]).await?;
        for (game, id) in kept {
            let Some(head) = heads.get(&game).filter(|_| seen.insert(id.clone())) else {
                continue;
            };
            let parents = conflicts::parents(state, &game).await?;
            if loadable.contains(&id) && !ancestry::lineage(&parents, head).contains(&id) {
                lines.push(format!("{game}: now {head}; {list} names {id}"));
            }
        }
    }
    Ok(lines)
}
