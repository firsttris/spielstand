//! Games left out of the web UI's lists. Only what a person sees changes, never what happens to
//! the saves.

use std::collections::BTreeSet;

use crate::{app::AppState, db::Db};

pub async fn all(db: &Db) -> anyhow::Result<BTreeSet<String>> {
    let rows: Vec<(String,)> = sqlx::query_as("SELECT game FROM hidden_games")
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(|(game,)| game).collect())
}

pub async fn set(state: &AppState, game: &str, hidden: bool) -> anyhow::Result<()> {
    let change = if hidden {
        "INSERT OR IGNORE INTO hidden_games (game) VALUES (?)"
    } else {
        "DELETE FROM hidden_games WHERE game = ?"
    };
    sqlx::query(change).bind(game).execute(&state.db).await?;
    state.mirror_wake.notify_one();
    Ok(())
}
