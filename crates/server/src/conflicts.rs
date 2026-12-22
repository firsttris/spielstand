//! The open conflict of a game as the chooser shows it: every side measured from the common
//! ancestor (play time, versions) and the files that differ. Versions in the trash still count:
//! their file lists are kept until they are removed for good.

use std::collections::BTreeMap;

use spielstand_core::{ancestry, compare};
use spielstand_protocol::{Ancestor, ConflictSide, ConflictView, FileEntry};

use crate::{app::AppState, db};

/// What the chooser needs of one version.
struct Row {
    device: String,
    created_at: String,
}

/// Every version of `game` ever stored (trash included, and what is left of removed ones) with
/// the versions it grew from: its parent and, for one that kept both sides of a conflict, the
/// branch it took in.
pub async fn parents(state: &AppState, game: &str) -> anyhow::Result<ancestry::Parents> {
    let rows: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, parent, merged_from FROM versions WHERE game = ?1
         UNION ALL SELECT id, parent, merged_from FROM removed_versions WHERE game = ?1",
    )
    .bind(game)
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, parent, merged_from)| (id, parent.into_iter().chain(merged_from).collect()))
        .collect())
}

async fn rows(state: &AppState, game: &str) -> anyhow::Result<BTreeMap<String, Row>> {
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT id, device, created_at FROM versions WHERE game = ?")
            .bind(game)
            .fetch_all(&state.db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, device, created_at)| (id, Row { device, created_at }))
        .collect())
}

/// How long was played for each version of `game`, also for those removed for good.
async fn played(state: &AppState, game: &str) -> anyhow::Result<BTreeMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT id, session_seconds FROM versions WHERE game = ?1 AND session_seconds IS NOT NULL
         UNION ALL
         SELECT id, session_seconds FROM removed_versions WHERE game = ?1 AND session_seconds IS NOT NULL",
    )
    .bind(game)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The files of one version, `None` when it was removed for good. Asked for the compared versions
/// only: the lists of a whole history are megabytes.
async fn files(state: &AppState, version: &str) -> anyhow::Result<Option<Vec<FileEntry>>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT files_json FROM versions WHERE id = ?")
        .bind(version)
        .fetch_optional(&state.db)
        .await?;
    row.map(|(json,)| Ok(serde_json::from_str(&json)?)).transpose()
}

/// The common ancestor of `versions` and its files, if it is still stored (trash included).
pub async fn ancestor_files(
    state: &AppState,
    game: &str,
    versions: &[&str],
) -> anyhow::Result<Option<Vec<FileEntry>>> {
    let parents = parents(state, game).await?;
    let Some(ancestor) = ancestry::common_ancestor(&parents, versions) else {
        return Ok(None);
    };
    files(state, &ancestor).await
}

/// One side measured from the ancestor: the sessions' play time and how many versions.
fn side(
    parents: &ancestry::Parents,
    played: &BTreeMap<String, i64>,
    version: &str,
    ancestor: Option<&str>,
) -> ConflictSide {
    let grew = ancestor.map(|a| ancestry::since(parents, version, a));
    ConflictSide {
        version: version.to_string(),
        played_seconds: grew.as_ref().map(|ids| {
            ids.iter()
                .filter_map(|id| played.get(id))
                .map(|s| (*s).max(0) as u64)
                .sum()
        }),
        versions_since: grew.map(|ids| ids.len() as u32),
    }
}

/// The chooser's view of `game`'s conflict between `head` and the `open` branches; `None` when
/// no conflict is open.
pub async fn view(
    state: &AppState,
    game: &str,
    head: Option<&str>,
    open: &[String],
    names: &BTreeMap<String, String>,
) -> anyhow::Result<Option<ConflictView>> {
    let Some(head) = head.filter(|_| !open.is_empty()) else {
        return Ok(None);
    };
    let (parents, rows) = (parents(state, game).await?, rows(state, game).await?);
    let played = played(state, game).await?;
    let mut branches: Vec<&String> = open.iter().filter(|b| rows.contains_key(*b)).collect();
    branches.sort_by_key(|b| (&rows[*b].created_at, *b));
    let sides: Vec<&str> = std::iter::once(head)
        .chain(branches.into_iter().map(String::as_str))
        .filter(|id| rows.contains_key(*id))
        .collect();
    // An ancestor removed for good is still in the graph but has no files left to compare.
    let ancestor = ancestry::common_ancestor(&parents, &sides).filter(|a| rows.contains_key(a));
    let ancestor_files = match &ancestor {
        Some(id) => files(state, id).await?,
        None => None,
    };
    let mut side_files = Vec::new();
    for id in &sides {
        // A side can only be gone by now when it was removed between the two reads.
        let Some(files) = files(state, id).await? else {
            return Ok(None);
        };
        side_files.push(files);
    }
    let side_refs: Vec<&[FileEntry]> = side_files.iter().map(Vec::as_slice).collect();
    let can_keep_both = match (ancestor_files.as_deref(), side_refs.as_slice()) {
        (Some(ancestor), [head, branch]) => compare::merge(ancestor, head, branch).is_some(),
        _ => false,
    };
    Ok(Some(ConflictView {
        can_keep_both,
        files: compare::compare(ancestor_files.as_deref(), &side_refs),
        sides: sides
            .iter()
            .map(|id| side(&parents, &played, id, ancestor.as_deref()))
            .collect(),
        ancestor: ancestor.map(|id| {
            let row = &rows[&id];
            Ancestor {
                device_name: names
                    .get(&row.device)
                    .cloned()
                    .unwrap_or_else(|| row.device.clone()),
                created_at: db::parse(&row.created_at),
                id,
            }
        }),
    }))
}
