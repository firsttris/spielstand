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
use sqlx::{
    SqliteExecutor,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions},
};

use crate::{file_names::FileNames, origin::Origins};

mod file_names;
mod waiting;
use file_names::write_file_names;
use waiting::write_waiting;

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

/// Brings the database up to date. For SQLite `sqlx` takes no lock, so two processes that begin at
/// the same moment (the service and a game's start after an update) may both try; the one that came
/// second fails, and finds it done when it looks again.
async fn migrate(pool: &SqlitePool) -> Result<(), sqlx::migrate::MigrateError> {
    let migrator = sqlx::migrate!("./migrations");
    for _ in migrator.iter() {
        if migrator.run(pool).await.is_ok() {
            return Ok(());
        }
    }
    migrator.run(pool).await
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
        migrate(&pool).await?;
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
    /// The manifest has the places of the saves of `game`, which has a base.
    pub(crate) async fn note_in_manifest(&self, game: &str) -> anyhow::Result<()> {
        if !self.was_in_manifest(game).await? {
            sqlx::query("UPDATE bases SET in_manifest = 1 WHERE game = ?")
                .bind(game)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn was_in_manifest(&self, game: &str) -> anyhow::Result<bool> {
        let row: Option<(bool,)> = sqlx::query_as("SELECT in_manifest FROM bases WHERE game = ?")
            .bind(game)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some_and(|(was,)| was))
    }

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

    /// [`Store::set_base`], when what its files are called is known: both or neither.
    pub async fn hold(&self, game: &str, base: &Base, names: &FileNames) -> anyhow::Result<()> {
        let mut tx = self.pool.begin().await?;
        write_base(&mut *tx, game, base).await?;
        write_file_names(&mut *tx, game, &base.version, names).await?;
        tx.commit().await?;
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
        write_file_names(&mut *tx, &meta.game, &meta.id, &FileNames::of(meta)).await?;
        tx.commit().await?;
        self.changed();
        Ok(())
    }

    /// Whether the package of version `id` may be needed on this PC: it is a game's base, or it
    /// waits for its upload, or a version does that was played on it (see `kept`).
    pub async fn needs_package(&self, id: &str) -> anyhow::Result<bool> {
        let (needed,): (bool,) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM bases WHERE version = ?1) OR EXISTS (
                 SELECT 1 FROM outbox WHERE id = ?1 OR json_extract(meta_json, '$.parent') = ?1)",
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

    /// After an update the service and a game started through the wrapper open the old database
    /// at the same moment.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_older_database_is_brought_up_to_date_by_several_processes_at_once() {
        for _ in 0..10 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("agent.db");
            let options = SqliteConnectOptions::new()
                .filename(&path)
                .create_if_missing(true);
            let old = SqlitePool::connect_with(options.journal_mode(SqliteJournalMode::Wal))
                .await
                .unwrap();
            let mut first = sqlx::migrate!("./migrations");
            first.migrations.to_mut().truncate(1);
            first.run(&old).await.unwrap();
            sqlx::query("INSERT INTO bases VALUES ('G', 'v1', 'h', '')")
                .execute(&old)
                .await
                .unwrap();
            old.close().await;
            let opened = futures::future::join_all((0..3).map(|_| {
                let path = path.clone();
                tokio::spawn(async move { Store::open(&path).await })
            }))
            .await;
            for store in opened {
                let base = store.unwrap().unwrap().base("G").await.unwrap().unwrap();
                assert_eq!(base.version, "v1");
            }
        }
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
