//! The demo's versions: packages of made-up save files.

use std::path::Path;

use chrono::{DateTime, Utc};
use spielstand_core::pack::{self, Source};
use spielstand_protocol::{Trigger, VersionMeta};

/// Stardew Valley keeps one folder per farm: Anna's and Ben's, on the given in-game day.
pub fn stardew(anna: &str, ben: &str) -> Vec<(String, String)> {
    let farm = |name: &str, id: u32, day: &str| {
        let dir = format!("<home>/.config/StardewValley/Saves/{name}_{id}");
        (format!("{dir}/{name}_{id}"), day.repeat(700))
    };
    vec![
        farm("Anna", 287_311_455, anna),
        farm("Ben", 341_902_118, ben),
        (
            "<home>/.config/StardewValley/startup_preferences".to_string(),
            "<StartupPreferences/>".to_string(),
        ),
    ]
}

/// The usual demo version: a save file and a settings file.
pub fn save_and_settings(game: &str, content: &str) -> Vec<(String, String)> {
    let slug = spielstand_core::slug(game);
    vec![
        (
            format!("<root:steam>/userdata/{slug}/save.sav"),
            content.repeat(512),
        ),
        (
            format!("<home>/.config/{slug}/settings.ini"),
            format!("[{game}]\nvolume=80\n"),
        ),
    ]
}

pub fn version(
    dir: &Path,
    game: &str,
    files: &[(String, String)],
    parent: Option<&str>,
    at: DateTime<Utc>,
    minutes: u64,
) -> anyhow::Result<(VersionMeta, std::path::PathBuf)> {
    let id = spielstand_core::new_version_id(at);
    let work = dir.join(&id);
    std::fs::create_dir_all(&work)?;
    let mut sources = vec![];
    for (i, (portable, content)) in files.iter().enumerate() {
        let path = work.join(i.to_string());
        std::fs::write(&path, content)?;
        sources.push(Source {
            portable: portable.clone(),
            path,
        });
    }
    let blob = dir.join(format!("{id}.tar.zst"));
    let packed = pack::pack(&sources, &blob)?;
    let meta = VersionMeta {
        id,
        game: game.into(),
        parent: parent.map(str::to_string),
        device: String::new(),
        created_at: at,
        trigger: Trigger::Session,
        session_seconds: Some(minutes * 60),
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: None,
        title: None,
        merged_from: None,
    };
    Ok((meta, blob))
}

/// Puts the game's oldest version into the trash, as retention did ten days ago.
pub async fn trash_oldest(db: &Path, game: &str) -> anyhow::Result<()> {
    let db = spielstand_server::db::open(db).await?;
    sqlx::query(
        "UPDATE versions SET deleted_at = ? WHERE id =
         (SELECT id FROM versions WHERE game = ? ORDER BY created_at LIMIT 1)",
    )
    .bind(spielstand_server::db::ts(Utc::now() - chrono::Duration::days(10)))
    .bind(game)
    .execute(&db)
    .await?;
    db.close().await;
    Ok(())
}
