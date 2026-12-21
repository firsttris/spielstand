//! A version names a state; what decides whether two PCs played apart is the saves it holds. Two
//! PCs can hold the same saves under different versions: another program copied them, or a PC
//! wrote its home differently until the server rewrote it (`home_paths`). That is not a conflict.
//! An upload whose parent is not the head therefore lands by content: holding the head's saves it
//! is stored without a conflict, and grown from the head's saves it continues the head.

/// Where an upload goes whose parent is not the head.
#[derive(Debug, PartialEq, Eq)]
pub enum Placement {
    /// The head (this id) holds the same saves: the version is kept, there is nothing to choose.
    SameAsHead(String),
    /// The parent holds the head's saves: the version continues the head with this id.
    OnHead(String),
    /// A second state: kept as a branch, a conflict is open.
    Branch,
}

/// Decides by content where an upload goes that could not move the head by its parent.
pub async fn place(
    tx: &mut sqlx::SqliteConnection,
    game: &str,
    parent: Option<&str>,
    content_hash: &str,
) -> anyhow::Result<Placement> {
    let head: Option<(String, String)> = sqlx::query_as(
        "SELECT v.id, v.content_hash FROM games g JOIN versions v ON v.id = g.head WHERE g.id = ?",
    )
    .bind(game)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((head, head_hash)) = head else {
        return Ok(Placement::Branch);
    };
    if head_hash == content_hash {
        return Ok(Placement::SameAsHead(head));
    }
    let parent_hash: Option<(String,)> = sqlx::query_as("SELECT content_hash FROM versions WHERE id = ?")
        .bind(parent)
        .fetch_optional(&mut *tx)
        .await?;
    Ok(match parent_hash {
        Some((hash,)) if hash == head_hash => Placement::OnHead(head),
        _ => Placement::Branch,
    })
}

/// The head now holds the saves `content_hash`: a branch holding the same saves has nothing left
/// to choose, so its conflict closes.
pub async fn settle(tx: &mut sqlx::SqliteConnection, game: &str, content_hash: &str) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE conflicts SET resolved_at = ? WHERE game = ? AND resolved_at IS NULL
           AND version IN (SELECT id FROM versions WHERE game = ? AND content_hash = ?)",
    )
    .bind(crate::db::now())
    .bind(game)
    .bind(game)
    .bind(content_hash)
    .execute(&mut *tx)
    .await?;
    Ok(())
}
