//! The outbox: versions that wait for their upload, until the server confirmed or refused them.

use std::path::PathBuf;

use spielstand_protocol::{UploadManifest, VersionMeta};
use sqlx::SqliteExecutor;

use super::{Pending, Store, now};

pub(super) async fn write_waiting(
    db: impl SqliteExecutor<'_>,
    meta: &VersionMeta,
    blob: &std::path::Path,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO outbox (id, game, meta_json, blob, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&meta.id)
    .bind(&meta.game)
    .bind(serde_json::to_string(meta)?)
    .bind(blob.to_string_lossy().to_string())
    .bind(now())
    .execute(db)
    .await?;
    Ok(())
}

async fn write_set_aside(db: impl SqliteExecutor<'_>, id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE outbox SET meta_json = json_set(meta_json, '$.setAside', json('true')) WHERE id = ?")
        .bind(id)
        .execute(db)
        .await
        .map(|_| ())
}

impl Store {
    pub async fn enqueue(&self, meta: &VersionMeta, blob: &std::path::Path) -> anyhow::Result<()> {
        write_waiting(&self.pool, meta, blob).await?;
        self.changed();
        Ok(())
    }

    /// [`Store::enqueue`] for a version that is not this PC's state (any more), from the start.
    pub(crate) async fn enqueue_set_aside(
        &self,
        meta: &VersionMeta,
        blob: &std::path::Path,
    ) -> anyhow::Result<()> {
        let mut tx = self.pool.begin().await?;
        write_waiting(&mut *tx, meta, blob).await?;
        write_set_aside(&mut *tx, &meta.id).await?;
        tx.commit().await?;
        self.changed();
        Ok(())
    }

    /// A person has a version of `game` loaded: what waits of it is not this PC's state any more
    /// (see `UploadManifest`). Returns the versions that were until now.
    pub async fn set_aside(&self, game: &str) -> anyhow::Result<Vec<String>> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "UPDATE outbox SET meta_json = json_set(meta_json, '$.setAside', json('true'))
             WHERE game = ? AND json_extract(meta_json, '$.setAside') IS NOT 1 RETURNING id",
        )
        .bind(game)
        .fetch_all(&self.pool)
        .await?;
        self.changed();
        Ok(rows.into_iter().map(|(id,)| id).collect())
    }

    /// [`Store::set_aside`] for one version.
    pub async fn set_aside_version(&self, id: &str) -> anyhow::Result<()> {
        write_set_aside(&self.pool, id).await?;
        self.changed();
        Ok(())
    }

    /// Takes [`Store::set_aside`] back for `versions`: nothing was loaded.
    pub async fn take_up_again(&self, versions: &[String]) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE outbox SET meta_json = json_remove(meta_json, '$.setAside')
             WHERE id IN (SELECT value FROM json_each(?))",
        )
        .bind(serde_json::to_string(versions)?)
        .execute(&self.pool)
        .await?;
        self.changed();
        Ok(())
    }

    pub(crate) async fn is_waiting(&self, id: &str) -> anyhow::Result<bool> {
        let (waits,): (bool,) = sqlx::query_as("SELECT EXISTS (SELECT 1 FROM outbox WHERE id = ?)")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        Ok(waits)
    }

    pub async fn is_set_aside(&self, id: &str) -> anyhow::Result<bool> {
        let (aside,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM outbox WHERE id = ? AND json_extract(meta_json, '$.setAside') = 1)",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(aside)
    }

    /// What waits for upload, in the order it was made: a version comes after its parent. Not by
    /// id, which starts with the time of a clock that may have been set back in between.
    pub async fn pending(&self) -> anyhow::Result<Vec<Pending>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT meta_json, blob FROM outbox ORDER BY rowid")
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter()
            .map(|(meta, blob)| {
                Ok(Pending {
                    meta: serde_json::from_str(&meta)?,
                    blob: PathBuf::from(blob),
                })
            })
            .collect()
    }

    /// The game of every version in the outbox.
    pub async fn pending_games(&self) -> anyhow::Result<Vec<String>> {
        let rows: Vec<(String,)> = sqlx::query_as("SELECT game FROM outbox")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(|(g,)| g).collect())
    }

    pub async fn pending_count(&self) -> anyhow::Result<i64> {
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM outbox")
            .fetch_one(&self.pool)
            .await?;
        Ok(n)
    }

    /// Forgets a version the server refused, or whose package is gone: out of the outbox, its
    /// later versions that are still waiting point to its parent instead, and when the disk was
    /// based on it, the game is based on that parent again (an empty version: on nothing) with an
    /// empty content hash, which no disk matches, so the next snapshot packs the save files anew.
    pub async fn forget_refused(&self, refused: &VersionMeta) -> anyhow::Result<()> {
        let mut tx = self.pool.begin().await?;
        let left = sqlx::query("DELETE FROM outbox WHERE id = ?")
            .bind(&refused.id)
            .execute(&mut *tx)
            .await?;
        if left.rows_affected() == 0 {
            // Another flow or process was first, or it arrived after all.
            return Ok(());
        }
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT id, meta_json FROM outbox WHERE game = ?")
            .bind(&refused.game)
            .fetch_all(&mut *tx)
            .await?;
        for (id, json) in rows {
            let mut waiting: UploadManifest = serde_json::from_str(&json)?;
            if waiting.meta.parent.as_deref() == Some(refused.id.as_str()) {
                waiting.meta.parent = refused.parent.clone();
                sqlx::query("UPDATE outbox SET meta_json = ? WHERE id = ?")
                    .bind(serde_json::to_string(&waiting)?)
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        let based: Option<(String,)> = sqlx::query_as("SELECT version FROM bases WHERE game = ?")
            .bind(&refused.game)
            .fetch_optional(&mut *tx)
            .await?;
        if based.is_some_and(|(v,)| v == refused.id) {
            // The parent's content is not known here: an empty hash never matches the disk
            sqlx::query("UPDATE bases SET version = ?, content_hash = '', updated_at = ? WHERE game = ?")
                .bind(refused.parent.as_deref().unwrap_or_default())
                .bind(now())
                .bind(&refused.game)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.changed();
        Ok(())
    }

    /// [`Store::confirmed`] for a version that was sent as this PC's state, if it still is that.
    pub async fn confirmed_unless_set_aside(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM outbox WHERE id = ? AND json_extract(meta_json, '$.setAside') IS NOT 1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        self.changed();
        Ok(())
    }

    pub async fn confirmed(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM outbox WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        self.changed();
        Ok(())
    }
}
