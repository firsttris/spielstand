//! What the files of each game are called (see `file_names`).

use std::collections::BTreeMap;

use sqlx::SqliteExecutor;

use super::Store;
use crate::file_names::FileNames;

pub(super) async fn write_file_names(
    db: impl SqliteExecutor<'_>,
    game: &str,
    version: &str,
    names: &FileNames,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO file_names (game, version, names) VALUES (?, ?, ?)
         ON CONFLICT (game) DO UPDATE SET version = excluded.version, names = excluded.names",
    )
    .bind(game)
    .bind(version)
    .bind(serde_json::to_string(names)?)
    .execute(db)
    .await?;
    Ok(())
}

impl Store {
    pub(crate) async fn set_file_names(
        &self,
        game: &str,
        version: &str,
        names: &FileNames,
    ) -> anyhow::Result<()> {
        write_file_names(&self.pool, game, version, names).await
    }

    /// The version the names of `game` are from.
    pub(crate) async fn named_by(&self, game: &str) -> anyhow::Result<Option<String>> {
        let row: Option<(String,)> = sqlx::query_as("SELECT version FROM file_names WHERE game = ?")
            .bind(game)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|(version,)| version))
    }

    /// What the files of `game` are called; none when that is not known.
    pub async fn file_names(&self, game: &str) -> anyhow::Result<FileNames> {
        let row: Option<(String,)> = sqlx::query_as("SELECT names FROM file_names WHERE game = ?")
            .bind(game)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row
            .map(|(json,)| serde_json::from_str(&json))
            .transpose()?
            .unwrap_or_default())
    }

    /// [`Store::file_names`] of every game, for a look at all of them.
    pub(crate) async fn all_file_names(&self) -> anyhow::Result<BTreeMap<String, FileNames>> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT game, names FROM file_names")
            .fetch_all(&self.pool)
            .await?;
        rows.into_iter()
            .map(|(game, json)| Ok((game, serde_json::from_str(&json)?)))
            .collect()
    }
}
