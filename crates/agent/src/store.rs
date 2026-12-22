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
use spielstand_protocol::{UploadManifest, VersionMeta};
use sqlx::{
    SqliteExecutor,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions},
};

use crate::origin::Origins;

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

/// Where the new base lies is not known then.
async fn write_base(db: impl SqliteExecutor<'_>, game: &str, base: &Base) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO bases (game, version, content_hash, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT (game) DO UPDATE SET version = excluded.version, content_hash = excluded.content_hash,
         updated_at = excluded.updated_at, origins = NULL",
    )
    .bind(game)
    .bind(&base.version)
    .bind(&base.content_hash)
    .bind(now())
    .execute(db)
    .await
    .map(|_| ())
}

async fn write_waiting(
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

    /// The game's base, and whether it still waits in the outbox. Both from one moment: the
    /// outbox is sent by every flow and process, whatever game it works on.
    pub async fn base_and_unsent(&self, game: &str) -> anyhow::Result<Option<(Base, bool)>> {
        let row: Option<(String, String, bool)> = sqlx::query_as(
            "SELECT version, content_hash, EXISTS (SELECT 1 FROM outbox WHERE outbox.id = bases.version)
             FROM bases WHERE game = ?",
        )
        .bind(game)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(version, content_hash, unsent)| {
            (
                Base {
                    version,
                    content_hash,
                },
                unsent,
            )
        }))
    }

    /// Where the saves of the game's base were found, if that is known (see `origin`).
    pub(crate) async fn origins(&self, game: &str) -> anyhow::Result<Option<Origins>> {
        let row: Option<(Option<String>,)> = sqlx::query_as("SELECT origins FROM bases WHERE game = ?")
            .bind(game)
            .fetch_optional(&self.pool)
            .await?;
        // Unreadable (from a later version of the agent) is not known.
        Ok(row
            .and_then(|(json,)| json)
            .and_then(|json| serde_json::from_str(&json).ok()))
    }

    /// Remembers where the saves of the base are, if that still is `version`.
    pub(crate) async fn set_origins(
        &self,
        game: &str,
        version: &str,
        origins: &Origins,
    ) -> anyhow::Result<()> {
        sqlx::query("UPDATE bases SET origins = ? WHERE game = ? AND version = ?")
            .bind(serde_json::to_string(origins).ok())
            .bind(game)
            .bind(version)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// The disk holds other saves than those of the base: it is based on nothing. The versions stay.
    pub(crate) async fn forget_base(&self, game: &str, version: &str) -> anyhow::Result<()> {
        sqlx::query("DELETE FROM bases WHERE game = ? AND version = ?")
            .bind(game)
            .bind(version)
            .execute(&self.pool)
            .await?;
        self.changed();
        Ok(())
    }

    /// Makes `base` what the disk holds.
    pub async fn set_base(&self, game: &str, base: &Base) -> anyhow::Result<()> {
        write_base(&self.pool, game, base).await?;
        self.changed();
        Ok(())
    }

    /// A new version of what the disk holds: it waits for its upload and is the game's base,
    /// both or neither.
    pub async fn record(&self, meta: &VersionMeta, blob: &std::path::Path) -> anyhow::Result<()> {
        let base = Base {
            version: meta.id.clone(),
            content_hash: meta.content_hash.clone(),
        };
        let mut tx = self.pool.begin().await?;
        write_waiting(&mut *tx, meta, blob).await?;
        write_base(&mut *tx, &meta.game, &base).await?;
        tx.commit().await?;
        self.changed();
        Ok(())
    }

    /// Whether the package of version `id` may be needed on this PC: it is a game's base, or it
    /// waits for its upload.
    pub async fn needs_package(&self, id: &str) -> anyhow::Result<bool> {
        let (needed,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM bases WHERE version = ?1) OR EXISTS (SELECT 1 FROM outbox WHERE id = ?1)",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(needed)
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
        write_waiting(&self.pool, meta, blob).await?;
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
    /// later versions that are still waiting point to its parent instead, and when the disk was based on it, the game
    /// is based on that parent again (an empty version: on nothing) with an empty content hash,
    /// which no disk matches, so the next snapshot packs the save files anew.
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

    /// The clock was set back between two offline sessions: the later version has the smaller id.
    #[tokio::test]
    async fn the_outbox_keeps_the_order_it_was_filled_in() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("agent.db")).await.unwrap();
        let version = |id: &str, parent: &str| VersionMeta {
            id: id.into(),
            game: "G".into(),
            parent: Some(parent.into()),
            device: "d".into(),
            created_at: Utc::now(),
            trigger: spielstand_protocol::Trigger::Session,
            session_seconds: None,
            content_hash: String::new(),
            blob_sha256: String::new(),
            blob_size: 0,
            files: vec![],
            prefix: None,
            title: None,
            merged_from: None,
        };
        for (id, parent) in [("b", "head"), ("a", "b")] {
            let blob = dir.path().join(id);
            store.enqueue(&version(id, parent), &blob).await.unwrap();
        }
        let waiting = store.pending().await.unwrap();
        let ids: Vec<&str> = waiting.iter().map(|p| p.meta.id.as_str()).collect();
        assert_eq!(ids, ["b", "a"], "the parent first");

        let base = |version: &str| Base {
            version: version.into(),
            content_hash: "h".into(),
        };
        store.set_base("G", &base("a")).await.unwrap();
        assert_eq!(store.base_and_unsent("G").await.unwrap(), Some((base("a"), true)));
        store.confirmed("a").await.unwrap();
        assert_eq!(
            store.base_and_unsent("G").await.unwrap(),
            Some((base("a"), false))
        );
    }
}
