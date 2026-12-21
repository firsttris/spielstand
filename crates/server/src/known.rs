//! Which version has a given content, and how it relates to what a device had: the agent's way
//! to tell "another tool brought a newer state" from "another tool put an older one back".

use spielstand_protocol::{KnownRequest, KnownResponse};

use crate::app::AppState;

/// Ancestors of `version`, nearest first, by following `parent` and, for a version that kept
/// both sides of a conflict, `merged_from`.
pub async fn ancestors(state: &AppState, version: &str) -> anyhow::Result<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "WITH RECURSIVE up(id, depth) AS (
             SELECT ?, 0
             UNION
             SELECT v.parent, up.depth + 1 FROM versions v JOIN up ON v.id = up.id
                 WHERE v.parent IS NOT NULL AND up.depth < 100000
             UNION
             SELECT v.merged_from, up.depth + 1 FROM versions v JOIN up ON v.id = up.id
                 WHERE v.merged_from IS NOT NULL AND up.depth < 100000
         )
         SELECT id FROM up WHERE depth > 0 GROUP BY id ORDER BY MIN(depth), id",
    )
    .bind(version)
    .fetch_all(&state.db)
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

pub async fn known(state: &AppState, req: &KnownRequest) -> anyhow::Result<KnownResponse> {
    // Imported versions are never adopted by a disk on their own: they only show the history.
    let candidates: Vec<(String, bool)> = sqlx::query_as(
        "SELECT v.id, EXISTS (SELECT 1 FROM conflicts c WHERE c.version = v.id AND c.resolved_at IS NULL)
         FROM versions v
         WHERE v.game = ? AND v.content_hash = ? AND v.deleted_at IS NULL AND v.trigger != 'import'
         ORDER BY v.created_at DESC",
    )
    .bind(&req.game)
    .bind(&req.content_hash)
    .fetch_all(&state.db)
    .await?;
    let Some(base) = req.base.as_deref() else {
        return Ok(match candidates.first() {
            Some((id, open)) => KnownResponse {
                version: Some(id.clone()),
                descends_from_base: true,
                is_open_branch: *open,
            },
            None => KnownResponse::default(),
        });
    };
    // Prefer a candidate that descends from the base: the same content may exist twice.
    let base_hash: Option<(String,)> = sqlx::query_as("SELECT content_hash FROM versions WHERE id = ?")
        .bind(base)
        .fetch_optional(&state.db)
        .await?;
    let mut fallback = None;
    for (id, open) in &candidates {
        let up = ancestors(state, id).await?;
        if up.iter().any(|a| a == base) || holds_saves(state, &up, base_hash.as_ref().map(|(h,)| h)).await? {
            return Ok(KnownResponse {
                version: Some(id.clone()),
                descends_from_base: true,
                is_open_branch: *open,
            });
        }
        fallback.get_or_insert((id.clone(), *open));
    }
    // The base itself under the content hash its rewritten file list has now
    // (`home_paths`): the disk still holds it, nothing was lost. Another version with the same
    // files that does not descend from the base would read as an overwrite.
    if let Some((id, open)) = candidates.iter().find(|(id, _)| id == base) {
        return Ok(KnownResponse {
            version: Some(id.clone()),
            descends_from_base: true,
            is_open_branch: *open,
        });
    }
    Ok(match fallback {
        Some((id, open)) => KnownResponse {
            version: Some(id),
            descends_from_base: false,
            is_open_branch: open,
        },
        None => KnownResponse::default(),
    })
}

/// One of `versions` holds the saves `hash`. The server places an upload on the head by its
/// saves (`same_saves`), so such an ancestor stands for the base it equals.
async fn holds_saves(state: &AppState, versions: &[String], hash: Option<&String>) -> anyhow::Result<bool> {
    let Some(hash) = hash else {
        return Ok(false);
    };
    let (found,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM versions WHERE content_hash = ? AND id IN (SELECT value FROM json_each(?)))",
    )
    .bind(hash)
    .bind(serde_json::to_string(versions)?)
    .fetch_one(&state.db)
    .await?;
    Ok(found)
}
