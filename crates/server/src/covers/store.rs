//! The covers on disk: `covers/<app id>.<jpg|png|webp>`, `covers/misses.json` and the Steam ids in
//! `steam-ids.json`. Everything here can be fetched again, so the mirror leaves it out.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use super::{Catalog, steam_ids::SteamIds};

pub const IDS_FILE: &str = "steam-ids.json";
const MISSES_FILE: &str = "misses.json";
/// Larger answers are not a cover (Steam's are 100–300 KB).
pub const MAX_COVER: usize = 4 * 1024 * 1024;

pub fn covers_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("covers")
}

/// The picture format by its first bytes; anything else (HTML, SVG, …) is not stored.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

/// The content type of a stored cover.
pub fn content_type(file: &str) -> &'static str {
    match file.rsplit('.').next() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        _ => "image/jpeg",
    }
}

/// `1145360.jpg` → 1145360. The demo's covers are SVG; fetched ones never are.
fn app_of(file: &str) -> Option<u32> {
    let (stem, ext) = file.rsplit_once('.')?;
    matches!(ext, "jpg" | "png" | "webp" | "svg")
        .then(|| stem.parse().ok())
        .flatten()
}

/// What is on disk; a missing or broken file counts as empty.
pub async fn load(data_dir: &Path) -> Catalog {
    let dir = covers_dir(data_dir);
    let mut files = BTreeMap::new();
    if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = app_of(&name) {
                files.insert(id, name);
            }
        }
    }
    Catalog {
        steam_ids: read_json(&data_dir.join(IDS_FILE)).await.unwrap_or_default(),
        files,
        misses: read_json(&dir.join(MISSES_FILE)).await.unwrap_or_default(),
    }
}

async fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&tokio::fs::read(path).await.ok()?).ok()
}

/// Writes next to the target and renames, so a reader never sees half a file.
async fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let tmp = dir.join(format!(".{name}.tmp"));
    tokio::fs::write(&tmp, bytes).await?;
    tokio::fs::rename(&tmp, dir.join(name)).await?;
    Ok(())
}

/// Stores a fetched cover; returns its file name.
pub async fn save_cover(data_dir: &Path, app: u32, bytes: &[u8]) -> anyhow::Result<String> {
    let ext = sniff(bytes).ok_or_else(|| anyhow::anyhow!("not a picture"))?;
    anyhow::ensure!(bytes.len() <= MAX_COVER, "cover too large");
    let name = format!("{app}.{ext}");
    write_atomic(&covers_dir(data_dir), &name, bytes).await?;
    Ok(name)
}

pub async fn save_misses(data_dir: &Path, misses: &BTreeMap<u32, u64>) -> anyhow::Result<()> {
    write_atomic(&covers_dir(data_dir), MISSES_FILE, &serde_json::to_vec(misses)?).await
}

pub async fn save_ids(data_dir: &Path, ids: &SteamIds) -> anyhow::Result<()> {
    write_atomic(data_dir, IDS_FILE, &serde_json::to_vec(ids)?).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_are_recognised() {
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 0]), Some("jpg"));
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some("webp"));
        assert_eq!(sniff(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), None);
        assert_eq!(sniff(b"<!doctype html>"), None);
        assert_eq!(sniff(b""), None);
    }

    #[tokio::test]
    async fn what_is_saved_is_loaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3];
        assert_eq!(
            save_cover(dir.path(), 1145360, &jpeg).await.unwrap(),
            "1145360.jpg"
        );
        assert!(save_cover(dir.path(), 1, b"<html>").await.is_err());
        save_misses(dir.path(), &BTreeMap::from([(413150, 7)]))
            .await
            .unwrap();
        save_ids(dir.path(), &BTreeMap::from([("Hades".into(), 1145360)]))
            .await
            .unwrap();
        std::fs::write(covers_dir(dir.path()).join("notes.txt"), "x").unwrap();

        let catalog = load(dir.path()).await;
        assert_eq!(catalog.file_of("Hades"), Some("1145360.jpg"));
        assert_eq!(catalog.misses, BTreeMap::from([(413150, 7)]));
        assert_eq!(catalog.files.len(), 1);
    }

    #[tokio::test]
    async fn an_empty_data_folder_is_an_empty_catalog() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).await, Catalog::default());
    }
}
