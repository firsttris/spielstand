//! Where an upload goes: it becomes the head, waits as a second state next to it, or is a state
//! the server knew before. In that order the parent, the saves (`same_saves`) and the history
//! (`known`) decide, all within the transaction that stores the upload.

use spielstand_protocol::{UploadStatus, VersionMeta};

use crate::{
    alerts, db, known,
    same_saves::{self, Placement},
    versions::try_move_head,
};

pub struct Placed {
    pub status: UploadStatus,
    /// The version the device's disk now holds.
    pub held: String,
    /// The device lost the state it had to an older or unrelated one; an alert is open.
    pub overwritten: bool,
}

fn placed(status: UploadStatus, held: &str) -> Placed {
    Placed {
        status,
        held: held.to_string(),
        overwritten: false,
    }
}

/// Moves the head to the stored upload `m` if its parent is the head, or by content
/// (`same_saves`); otherwise keeps it as a branch with an open conflict. Holding the head's
/// saves, it is `Known`: the server had this state already, and the device holds the head. So it
/// is with the saves of any other version, unless the game itself wrote them: the head stays.
pub async fn place(tx: &mut sqlx::SqliteConnection, device: &str, m: &VersionMeta) -> anyhow::Result<Placed> {
    if let Some(overwritten) = place_seen_before(tx, device, m).await? {
        return Ok(Placed {
            overwritten,
            ..placed(UploadStatus::Known, &m.id)
        });
    }
    if try_move_head(tx, &m.game, &m.id, m.parent.as_deref()).await? {
        same_saves::settle(tx, &m.game, &m.content_hash).await?;
        return Ok(placed(UploadStatus::Head, &m.id));
    }
    match same_saves::place(tx, &m.game, m.parent.as_deref(), &m.content_hash).await? {
        Placement::SameAsHead(head) => Ok(placed(UploadStatus::Known, &head)),
        Placement::OnHead(head) if try_move_head(tx, &m.game, &m.id, Some(&head)).await? => {
            same_saves::settle(tx, &m.game, &m.content_hash).await?;
            Ok(placed(UploadStatus::Head, &m.id))
        }
        _ => {
            open_conflict(tx, device, m).await?;
            Ok(placed(UploadStatus::Branch, &m.id))
        }
    }
}

/// Saves another version held before, brought by something else than the game, are that state
/// again: the upload takes its place in the history, next to the version it equals, and moves no
/// head. Were its parent the state it replaced, everything would take it for progress on that
/// state. Returns whether the device lost a state by it; `None` when the upload is to be placed
/// as usual.
async fn place_seen_before(
    tx: &mut sqlx::SqliteConnection,
    device: &str,
    m: &VersionMeta,
) -> anyhow::Result<Option<bool>> {
    let head: Option<(String,)> =
        sqlx::query_as("SELECT v.content_hash FROM games g JOIN versions v ON v.id = g.head WHERE g.id = ?")
            .bind(&m.game)
            .fetch_optional(&mut *tx)
            .await?;
    // Nothing to go back from, or the current state itself.
    if head.is_none_or(|(hash,)| hash == m.content_hash) {
        return Ok(None);
    }
    let Some(seen) = known::seen_before(tx, m).await? else {
        return Ok(None);
    };
    sqlx::query("UPDATE versions SET parent = ? WHERE id = ?")
        .bind(&seen.version)
        .bind(&m.id)
        .execute(&mut *tx)
        .await?;
    // Only a state the server still has can be put back.
    match seen.lost {
        Some(lost) if known::keep(tx, &lost).await? => {
            alerts::open_one(tx, device, &m.game, &lost, &m.id).await?;
            Ok(Some(true))
        }
        _ => Ok(Some(false)),
    }
}

/// A second state waits for a choice. If the device played on from one that waits already, it is
/// the same side of the conflict: only the newer one is left to choose. Another device's child
/// stays a side of its own, two people may have played it.
async fn open_conflict(tx: &mut sqlx::SqliteConnection, device: &str, m: &VersionMeta) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE conflicts SET resolved_at = ? WHERE version = ? AND device = ? AND resolved_at IS NULL",
    )
    .bind(db::now())
    .bind(&m.parent)
    .bind(device)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE versions SET branch = 1 WHERE id = ?")
        .bind(&m.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO conflicts (version, game, device, created_at) VALUES (?, ?, ?, ?)")
        .bind(&m.id)
        .bind(&m.game)
        .bind(device)
        .bind(db::now())
        .execute(&mut *tx)
        .await?;
    Ok(())
}
