//! Which version has a given content, and how it relates to what a device had: the way to tell
//! "another tool brought a newer state" from "another tool put an older one back". Asked by the
//! agent before it uploads, and by the server itself when an upload comes without the question
//! (the PC was offline). Versions in the trash count, and so does what is left of removed ones.

use spielstand_protocol::{KnownRequest, KnownResponse, Trigger, VersionMeta};
use sqlx::SqliteConnection;

use crate::app::AppState;

/// Whether `version`, which is not here, is one the current state left behind: removed here, or
/// missing (a mirror that lacked it) while the current state grew from it.
pub async fn was_left_behind(state: &AppState, version: &str) -> anyhow::Result<bool> {
    let mut conn = state.db.acquire().await?;
    let (removed,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM removed_versions WHERE id = ?)")
        .bind(version)
        .fetch_one(&mut *conn)
        .await?;
    if removed {
        return Ok(true);
    }
    let heads: Vec<(String,)> = sqlx::query_as(
        "SELECT head FROM games WHERE head IS NOT NULL AND id IN (
             SELECT game FROM versions WHERE parent = ?1 OR merged_from = ?1
             UNION SELECT game FROM removed_versions WHERE parent = ?1 OR merged_from = ?1)",
    )
    .bind(version)
    .fetch_all(&mut *conn)
    .await?;
    for (head,) in heads {
        if grew_from(&mut conn, &head, version).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The versions `device` holds that wait for a choice, also if another PC uploaded them.
pub async fn held_open(conn: &mut SqliteConnection, device: &str) -> anyhow::Result<Vec<String>> {
    let bases: Vec<(String, String)> = sqlx::query_as(
        "SELECT game, version FROM device_bases b WHERE device = ? AND EXISTS (
             SELECT 1 FROM conflicts c WHERE c.game = b.game AND c.resolved_at IS NULL)",
    )
    .bind(device)
    .fetch_all(&mut *conn)
    .await?;
    let mut held = vec![];
    for (game, base) in bases {
        if waits_for_choice(conn, &game, &base).await? {
            held.push(base);
        }
    }
    Ok(held)
}

/// A state still to choose is `version` or was played on from it, and the current state did not
/// grow from it.
async fn waits_for_choice(conn: &mut SqliteConnection, game: &str, version: &str) -> anyhow::Result<bool> {
    let head: Option<(String,)> = sqlx::query_as("SELECT head FROM games WHERE id = ? AND head IS NOT NULL")
        .bind(game)
        .fetch_optional(&mut *conn)
        .await?;
    if let Some((head,)) = head
        && grew_from(conn, &head, version).await?
    {
        return Ok(false);
    }
    for open in crate::versions::open_branches(conn, game).await? {
        if grew_from(conn, &open, version).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `version` is `from` or has it among its ancestors, or a version with the same saves: two PCs can
/// bring one state under two ids.
pub async fn grew_from(conn: &mut SqliteConnection, version: &str, from: &str) -> anyhow::Result<bool> {
    let mut line = ancestors(conn, version).await?;
    line.push(version.to_string());
    if line.iter().any(|id| id == from) {
        return Ok(true);
    }
    let saves = content_of(conn, from).await?;
    holds_saves(conn, &line, saves.as_deref()).await
}

/// Ancestors of `version`, nearest first, by following `parent` and, for a version that kept
/// both sides of a conflict, `merged_from`.
pub async fn ancestors(conn: &mut SqliteConnection, version: &str) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "WITH RECURSIVE up(id, depth) AS (
             SELECT ?, 0
             UNION
             SELECT v.parent, up.depth + 1 FROM versions v JOIN up ON v.id = up.id
                 WHERE v.parent IS NOT NULL AND up.depth < 100000
             UNION
             SELECT v.merged_from, up.depth + 1 FROM versions v JOIN up ON v.id = up.id
                 WHERE v.merged_from IS NOT NULL AND up.depth < 100000
             UNION
             SELECT r.parent, up.depth + 1 FROM removed_versions r JOIN up ON r.id = up.id
                 WHERE r.parent IS NOT NULL AND up.depth < 100000
             UNION
             SELECT r.merged_from, up.depth + 1 FROM removed_versions r JOIN up ON r.id = up.id
                 WHERE r.merged_from IS NOT NULL AND up.depth < 100000
         )
         SELECT id FROM up WHERE depth > 0 GROUP BY id ORDER BY MIN(depth), id",
    )
    .bind(version)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// The hash of the saves `version` holds or held.
pub async fn content_of(conn: &mut SqliteConnection, version: &str) -> anyhow::Result<Option<String>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT content_hash FROM versions WHERE id = ?
         UNION ALL SELECT content_hash FROM removed_versions WHERE id = ?",
    )
    .bind(version)
    .bind(version)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.and_then(|(hash,)| hash))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Live,
    Trash,
    Removed,
}

/// A version that holds (or held) the saves asked for.
struct Candidate {
    id: String,
    place: Place,
    ancestors: Vec<String>,
    /// It grew from the base, or from the saves the base holds.
    newer: bool,
}

/// Every version of `game` with the saves `hash`, the ones at hand first. Imported versions are
/// never adopted by a disk on their own: they only show the history.
async fn candidates(
    conn: &mut SqliteConnection,
    game: &str,
    hash: &str,
    base: Option<&str>,
) -> anyhow::Result<Vec<Candidate>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT id, place FROM (
             SELECT v.id, v.created_at, v.deleted_at IS NOT NULL AS place
             FROM versions v WHERE v.game = ? AND v.content_hash = ? AND v.trigger != 'import'
             UNION ALL
             SELECT r.id, '', 2 FROM removed_versions r WHERE r.game = ? AND r.content_hash = ?
         ) ORDER BY place, created_at DESC",
    )
    .bind(game)
    .bind(hash)
    .bind(game)
    .bind(hash)
    .fetch_all(&mut *conn)
    .await?;
    let base_hash = match base {
        Some(base) => content_of(conn, base).await?,
        None => None,
    };
    let mut found = vec![];
    for (id, place) in rows {
        let ancestors = ancestors(conn, &id).await?;
        let newer = base.is_none_or(|base| ancestors.iter().any(|a| a == base))
            || holds_saves(conn, &ancestors, base_hash.as_deref()).await?;
        let place = match place {
            0 => Place::Live,
            1 => Place::Trash,
            _ => Place::Removed,
        };
        found.push(Candidate {
            id,
            place,
            ancestors,
            newer,
        });
    }
    Ok(found)
}

/// One of `versions` holds the saves `hash`. The server places an upload on the head by its
/// saves (`same_saves`), so such an ancestor stands for the base it equals.
async fn holds_saves(
    conn: &mut SqliteConnection,
    versions: &[String],
    hash: Option<&str>,
) -> anyhow::Result<bool> {
    let Some(hash) = hash else {
        return Ok(false);
    };
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (
             SELECT 1 FROM versions WHERE content_hash = ?1 AND id IN (SELECT value FROM json_each(?2))
             UNION ALL
             SELECT 1 FROM removed_versions WHERE content_hash = ?1 AND id IN (SELECT value FROM json_each(?2)))",
    )
    .bind(hash)
    .bind(serde_json::to_string(versions)?)
    .fetch_one(&mut *conn)
    .await?;
    Ok(found)
}

/// Takes `version` out of the trash if it is there: something needs it again. `false` when the
/// server does not have it (any more).
pub async fn keep(conn: &mut SqliteConnection, version: &str) -> anyhow::Result<bool> {
    let done = sqlx::query("UPDATE versions SET deleted_at = NULL WHERE id = ?")
        .bind(version)
        .execute(&mut *conn)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// The version the asking device should take its disk for. A removed one is not an answer: the
/// device has to upload those saves again, and `seen_before` tells then what they are.
pub async fn known(state: &AppState, req: &KnownRequest) -> anyhow::Result<KnownResponse> {
    let mut conn = state.db.acquire().await?;
    let base = req.base.as_deref();
    let found = candidates(&mut conn, &req.game, &req.content_hash, base).await?;
    // Prefer a candidate that descends from the base: the same content may exist twice. Then the
    // base itself, under the content hash its rewritten file list has now (`home_paths`): the
    // disk still holds it, nothing was lost. Another version with the same files that does not
    // descend from the base would read as an overwrite.
    let stored = || found.iter().filter(|c| c.place != Place::Removed);
    let Some(answer) = stored()
        .find(|c| c.newer)
        .or_else(|| stored().find(|c| Some(c.id.as_str()) == base))
        .or_else(|| stored().next())
    else {
        return Ok(KnownResponse::default());
    };
    if answer.place == Place::Trash && !keep(&mut conn, &answer.id).await? {
        return Ok(KnownResponse::default());
    }
    Ok(KnownResponse {
        version: Some(answer.id.clone()),
        descends_from_base: found.iter().any(|c| c.newer) || Some(answer.id.as_str()) == base,
        is_open_branch: waits_for_choice(&mut conn, &req.game, &answer.id).await?,
    })
}

/// An upload with saves the server had before.
pub struct SeenBefore {
    /// The version that held them.
    pub version: String,
    /// The state the PC had, when these saves are no step forward from it.
    pub lost: Option<String>,
}

/// Whether the disk went to the saves of upload `m` by itself, back or ahead to a state the
/// server knew. A game that wrote them is something else, however old they are: a new game
/// starts with the same bytes every time.
pub async fn seen_before(conn: &mut SqliteConnection, m: &VersionMeta) -> anyhow::Result<Option<SeenBefore>> {
    if matches!(m.trigger, Trigger::Session | Trigger::Interim) {
        return Ok(None);
    }
    let parent = m.parent.as_deref();
    let parent_hash = match parent {
        Some(parent) => content_of(conn, parent).await?,
        None => None,
    };
    if parent_hash.as_deref() == Some(m.content_hash.as_str()) {
        return Ok(None);
    }
    let mut found = candidates(conn, &m.game, &m.content_hash, parent).await?;
    // Not what grew from `m` itself, if it was removed and is sent again.
    found.retain(|c| c.id != m.id && !c.ancestors.contains(&m.id));
    let before = match parent {
        Some(parent) => ancestors(conn, parent).await?,
        None => vec![],
    };
    // The nearest state the PC came through, else one it could have moved on to, else any.
    let back = before.iter().find(|id| found.iter().any(|c| c.id == **id));
    let ahead = found.iter().find(|c| c.newer).map(|c| &c.id);
    let Some(version) = back.or(ahead).or(found.first().map(|c| &c.id)) else {
        return Ok(None);
    };
    Ok(Some(SeenBefore {
        version: version.clone(),
        lost: parent
            .filter(|_| back.is_some() || ahead.is_none())
            .map(str::to_string),
    }))
}
