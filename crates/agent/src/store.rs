//! The agent's memory: per game the version the disk holds (`base`), and the outbox of
//! versions that are packed but not yet confirmed by the server.

use std::{
    path::PathBuf,
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use chrono::{SecondsFormat, Utc};
use spielstand_protocol::VersionMeta;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

#[derive(Clone)]
pub struct Store {
    pool: SqlitePool,
    /// Counts the changes to bases and the outbox, each after it is done: what was read from the
    /// server before may no longer fit (see `pass`).
    changes: Arc<AtomicU64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    pub version: String,
    pub content_hash: String,
}

#[derive(Clone, Debug)]
pub struct Pending {
    pub meta: VersionMeta,
    pub blob: PathBuf,
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl Store {
    /// How many bases and outbox entries were changed so far.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }

    fn changed(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
    }

    pub async fn open(path: &std::path::Path) -> anyhow::Result<Self> {
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let options = SqliteConnectOptions::from_str(&format!("sqlite://{}", path.display()))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await?;
        sqlx::migrate!("./migrations").run(&pool).await?;
        Ok(Self {
            pool,
            changes: Arc::default(),
        })
    }

    pub async fn base(&self, game: &str) -> anyhow::Result<Option<Base>> {
        let row: Option<(String, String)> =
            sqlx::query_as("SELECT version, content_hash FROM bases WHERE game = ?")
                .bind(game)
                .fetch_optional(&self.pool)
                .await?;
        Ok(row.map(|(version, content_hash)| Base {
            version,
            content_hash,
        }))
    }

    pub async fn set_base(&self, game: &str, base: &Base) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO bases (game, version, content_hash, updated_at) VALUES (?, ?, ?, ?)
             ON CONFLICT (game) DO UPDATE SET version = excluded.version, content_hash = excluded.content_hash,
             updated_at = excluded.updated_at",
        )
        .bind(game)
        .bind(&base.version)
        .bind(&base.content_hash)
        .bind(now())
        .execute(&self.pool)
        .await?;
        self.changed();
        Ok(())
    }

    pub async fn tracked_games(&self) -> anyhow::Result<Vec<String>> {
        let rows: Vec<(String,)> = sqlx::query_as("SELECT game FROM bases ORDER BY game")
            .fetch_all(&self.pool)
            .await?;
        Ok(rows.into_iter().map(|(g,)| g).collect())
    }

    /// The games whose base changed last (a backup or a load), newest first, with the time.
    pub async fn recent(&self, limit: u32) -> anyhow::Result<Vec<(String, chrono::DateTime<Utc>)>> {
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT game, updated_at FROM bases ORDER BY updated_at DESC LIMIT ?")
                .bind(limit)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .filter_map(|(game, at)| Some((game, at.parse().ok()?)))
            .collect())
    }

    pub async fn enqueue(&self, meta: &VersionMeta, blob: &std::path::Path) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO outbox (id, game, meta_json, blob, created_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&meta.id)
        .bind(&meta.game)
        .bind(serde_json::to_string(meta)?)
        .bind(blob.to_string_lossy().to_string())
        .bind(now())
        .execute(&self.pool)
        .await?;
        self.changed();
        Ok(())
    }

    pub async fn pending(&self) -> anyhow::Result<Vec<Pending>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT meta_json, blob FROM outbox ORDER BY id")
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

    /// Forgets a version the server refused: out of the outbox, its later versions that are
    /// still waiting point to its parent instead, and when the disk was based on it, the game
    /// is based on that parent again (an empty version: on nothing) with an empty content hash,
    /// which no disk matches, so the next snapshot packs the save files anew.
    pub async fn forget_refused(&self, refused: &VersionMeta) -> anyhow::Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM outbox WHERE id = ?")
            .bind(&refused.id)
            .execute(&mut *tx)
            .await?;
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT id, meta_json FROM outbox WHERE game = ?")
            .bind(&refused.game)
            .fetch_all(&mut *tx)
            .await?;
        for (id, json) in rows {
            let mut meta: VersionMeta = serde_json::from_str(&json)?;
            if meta.parent.as_deref() == Some(refused.id.as_str()) {
                meta.parent = refused.parent.clone();
                sqlx::query("UPDATE outbox SET meta_json = ? WHERE id = ?")
                    .bind(serde_json::to_string(&meta)?)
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

    pub async fn confirmed(&self, id: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM outbox WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        self.changed();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_games_synced_last_come_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("agent.db")).await.unwrap();
        let base = |v: &str| Base {
            version: v.into(),
            content_hash: format!("h{v}"),
        };
        for (game, version) in [("Hades", "v1"), ("Celeste", "v2"), ("Hades", "v3")] {
            store.set_base(game, &base(version)).await.unwrap();
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let games: Vec<String> = store
            .recent(5)
            .await
            .unwrap()
            .into_iter()
            .map(|(g, _)| g)
            .collect();
        assert_eq!(games, ["Hades", "Celeste"]);
        assert_eq!(store.recent(1).await.unwrap().len(), 1);
    }
}
