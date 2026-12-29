//! Where an upload goes: it becomes the head, waits as a second state next to it, or is a state
//! the server knew before. In that order the parent, the saves (`same_saves`) and the history
//! (`known`) decide, all within the transaction that stores the upload.

use spielstand_protocol::{UploadStatus, VersionMeta};

use crate::{
    alerts, custom_games, db, known,
    same_saves::{self, Placement},
    versions::try_move_head,
};

pub struct Placed {
    pub status: UploadStatus,
    /// The version the device's disk now holds; `None` when the upload does not tell.
    pub held: Option<String>,
    /// The device lost the state it had to an older or unrelated one; an alert is open.
    pub overwritten: bool,
}

fn placed(status: UploadStatus, held: &str) -> Placed {
    Placed {
        status,
        held: Some(held.to_string()),
        overwritten: false,
    }
}

/// Moves the head to the stored upload `m` if its parent is the head, or by content
/// (`same_saves`); otherwise keeps it as a branch with an open conflict. Holding the head's
/// saves, it is `Known`: the server had this state already, and the device holds the head. So it
/// is with the saves of any other version, unless the game itself wrote them: the head stays. It
/// stays as well when the device `set_aside` the state: a person went on from another one.
pub async fn place(
    tx: &mut sqlx::SqliteConnection,
    device: &str,
    m: &VersionMeta,
    set_aside: bool,
) -> anyhow::Result<Placed> {
    if set_aside && head_hash(tx, &m.game).await?.is_some() {
        if let Some(seen) = known::seen_before(tx, m).await? {
            grow_from(tx, m, &seen.version).await?;
        }
        return Ok(Placed {
            status: UploadStatus::Known,
            held: None,
            overwritten: false,
        });
    }
    // An unapproved `--extend` proposal on a known game backs up only for its proposing device:
    // never advance the head so other devices cannot pull files from paths not yet taken over.
    if custom_games::is_proposed_extension(tx, device, &m.game).await? {
        return Ok(placed(UploadStatus::Known, &m.id));
    }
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
        _ if is_first(tx, m).await? && try_move_head(tx, &m.game, &m.id, None).await? => {
            Ok(placed(UploadStatus::Head, &m.id))
        }
        _ => {
            open_conflict(tx, device, m).await?;
            Ok(placed(UploadStatus::Branch, &m.id))
        }
    }
}

/// No PC brought a state of the game before: there is nothing to choose from, also when the upload
/// names a parent, one that a server lost before this one was rebuilt.
async fn is_first(tx: &mut sqlx::SqliteConnection, m: &VersionMeta) -> anyhow::Result<bool> {
    let (others,): (bool,) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM versions WHERE game = ?1 AND id != ?2 AND trigger != 'import'
             UNION ALL SELECT 1 FROM removed_versions WHERE game = ?1)",
    )
    .bind(&m.game)
    .bind(&m.id)
    .fetch_one(&mut *tx)
    .await?;
    Ok(!others)
}

/// The hash of the current state's saves.
async fn head_hash(tx: &mut sqlx::SqliteConnection, game: &str) -> anyhow::Result<Option<String>> {
    let head: Option<(String,)> =
        sqlx::query_as("SELECT v.content_hash FROM games g JOIN versions v ON v.id = g.head WHERE g.id = ?")
            .bind(game)
            .fetch_optional(&mut *tx)
            .await?;
    Ok(head.map(|(hash,)| hash))
}

async fn grow_from(tx: &mut sqlx::SqliteConnection, m: &VersionMeta, parent: &str) -> anyhow::Result<()> {
    sqlx::query("UPDATE versions SET parent = ? WHERE id = ?")
        .bind(parent)
        .bind(&m.id)
        .execute(&mut *tx)
        .await?;
    Ok(())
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
    // Nothing to go back from, or the current state itself.
    if head_hash(tx, &m.game)
        .await?
        .is_none_or(|hash| hash == m.content_hash)
    {
        return Ok(None);
    }
    let Some(seen) = known::seen_before(tx, m).await? else {
        return Ok(None);
    };
    grow_from(tx, m, &seen.version).await?;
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
