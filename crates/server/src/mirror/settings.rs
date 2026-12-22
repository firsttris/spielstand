//! What people chose, in `_state/settings.json`: modes, custom games, and each PC's folders and
//! prefixes. Without it a rebuilt server would sync the games that were only to be backed up.
//! A file of its own, so damage to it costs nothing else.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use spielstand_core::custom;
use spielstand_protocol::{CustomGame, SaveMode};

use super::{Remote, state};
use crate::{app::AppState, db, importer::IMPORT_DEVICE, modes};

const SETTINGS: &str = "_state/settings.json";

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ServerSettings {
    default_mode: SaveMode,
    game_modes: BTreeMap<String, SaveMode>,
    custom_games: Vec<MirroredGame>,
    /// By id: a PC that pairs with the rebuilt server is recognised by it.
    devices: BTreeMap<String, MirroredDevice>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MirroredGame {
    game: CustomGame,
    #[serde(default)]
    proposed_by: Option<String>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct MirroredDevice {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    removed_at: Option<String>,
    game_folders: Vec<String>,
    prefixes: BTreeMap<String, String>,
}

async fn devices(state: &AppState) -> anyhow::Result<BTreeMap<String, MirroredDevice>> {
    let rows: Vec<(String, String, Option<String>, String)> =
        sqlx::query_as("SELECT id, name, removed_at, game_folders FROM devices WHERE id != ?")
            .bind(IMPORT_DEVICE)
            .fetch_all(&state.db)
            .await?;
    let choices: Vec<(String, String, String)> =
        sqlx::query_as("SELECT device, game, prefix FROM prefix_choices")
            .fetch_all(&state.db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(id, name, removed_at, folders)| {
            let prefixes = choices
                .iter()
                .filter(|(device, _, _)| *device == id)
                .map(|(_, game, prefix)| (game.clone(), prefix.clone()))
                .collect();
            let device = MirroredDevice {
                name,
                removed_at,
                game_folders: serde_json::from_str(&folders).unwrap_or_default(),
                prefixes,
            };
            (id, device)
        })
        .collect())
}

async fn custom_games(state: &AppState) -> anyhow::Result<Vec<MirroredGame>> {
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT definition, proposed_by FROM custom_games ORDER BY name")
            .fetch_all(&state.db)
            .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(definition, proposed_by)| {
            let game = serde_json::from_str(&definition).ok()?;
            Some(MirroredGame { game, proposed_by })
        })
        .collect())
}

pub async fn write(state: &AppState, remote: &dyn Remote) -> anyhow::Result<()> {
    let settings = ServerSettings {
        default_mode: modes::default_mode(state).await?,
        game_modes: modes::game_modes(state).await?,
        custom_games: custom_games(state).await?,
        devices: devices(state).await?,
    };
    state::put_json(state, remote, &settings, SETTINGS).await
}

/// Brings back what is not chosen here yet, all or nothing. Returns what a person has to look at.
pub async fn restore(state: &AppState, remote: &dyn Remote) -> anyhow::Result<Vec<String>> {
    let files = remote.list_dir(state::DIR).await?;
    let mut damaged = vec![];
    let found: Option<ServerSettings> =
        state::get_json(state, remote, &files, SETTINGS, &mut damaged).await?;
    let Some(settings) = found else {
        if damaged.is_empty() {
            tracing::warn!(
                "the mirror was written by an older server and holds no modes and custom games: set them \
                 before you pair the PCs, as every game is on Synchronize"
            );
        }
        return Ok(damaged
            .iter()
            .map(|file| {
                format!(
                    "{file} is damaged: set the modes, custom games, folders and prefixes again before you \
                     pair the PCs, as every game is on Synchronize"
                )
            })
            .collect());
    };
    let mut tx = state.db.begin().await?;
    restore_modes(&mut tx, &settings).await?;
    for (id, device) in &settings.devices {
        restore_device(&mut tx, id, device).await?;
    }
    let mut problems = vec![];
    for custom in &settings.custom_games {
        // The file lies where others may write: it names no place the web UI would refuse.
        match custom::check(&custom.game) {
            Ok(game) => restore_game(&mut tx, &game, custom.proposed_by.as_deref()).await?,
            Err(e) => problems.push(format!("custom game {}: {e}", custom.game.name)),
        }
    }
    tx.commit().await?;
    Ok(problems)
}

/// Where a mode is set here and in the mirror (a server from an old backup), nobody can tell
/// which is newer: backing up only wins, as it never writes to a disk.
async fn restore_modes(tx: &mut sqlx::SqliteConnection, settings: &ServerSettings) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO server_settings (key, value) VALUES (?, ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value WHERE excluded.value = ?",
    )
    .bind(modes::DEFAULT_MODE)
    .bind(modes::name(settings.default_mode))
    .bind(modes::name(SaveMode::Backup))
    .execute(&mut *tx)
    .await?;
    for (game, mode) in &settings.game_modes {
        sqlx::query(
            "INSERT INTO game_modes (game, mode) VALUES (?, ?)
             ON CONFLICT (game) DO UPDATE SET mode = excluded.mode WHERE excluded.mode = ?",
        )
        .bind(game)
        .bind(modes::name(*mode))
        .bind(modes::name(SaveMode::Backup))
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

async fn restore_device(
    tx: &mut sqlx::SqliteConnection,
    id: &str,
    device: &MirroredDevice,
) -> anyhow::Result<()> {
    sqlx::query("INSERT OR IGNORE INTO devices (id, name, created_at, removed_at) VALUES (?, ?, ?, ?)")
        .bind(id)
        .bind(&device.name)
        .bind(db::now())
        .bind(&device.removed_at)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE devices SET game_folders = ? WHERE id = ? AND game_folders = '[]'")
        .bind(serde_json::to_string(&device.game_folders)?)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (game, prefix) in &device.prefixes {
        sqlx::query("INSERT OR IGNORE INTO prefix_choices (device, game, prefix) VALUES (?, ?, ?)")
            .bind(id)
            .bind(game)
            .bind(prefix)
            .execute(&mut *tx)
            .await?;
    }
    Ok(())
}

async fn restore_game(
    tx: &mut sqlx::SqliteConnection,
    game: &CustomGame,
    proposed_by: Option<&str>,
) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT OR IGNORE INTO custom_games (name, definition, proposed_by, changed_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&game.name)
    .bind(serde_json::to_string(game)?)
    .bind(proposed_by)
    .bind(db::now())
    .execute(&mut *tx)
    .await?;
    Ok(())
}
