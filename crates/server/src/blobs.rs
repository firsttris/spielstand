//! Packages on disk, addressed by their SHA-256. Written to a temporary file first, checked,
//! then moved into place, so a half-received upload never looks like a version.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub fn path(blobs_dir: &Path, sha: &str) -> PathBuf {
    let prefix = sha.get(..2).unwrap_or("00");
    blobs_dir.join(prefix).join(format!("{sha}.tar.zst"))
}

pub struct Received {
    pub tmp: tempfile::TempPath,
    pub sha256: String,
    pub size: u64,
}

/// Moves a received package into the store; an existing identical package is kept. One of
/// another size was cut off while it was written, and is replaced.
pub async fn store(blobs_dir: &Path, received: Received) -> anyhow::Result<PathBuf> {
    let target = path(blobs_dir, &received.sha256);
    if tokio::fs::metadata(&target)
        .await
        .is_ok_and(|m| m.len() == received.size)
    {
        return Ok(target);
    }
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    received.tmp.persist(&target)?;
    Ok(target)
}

/// Whether the store holds the package `sha`, whole.
pub async fn holds(blobs_dir: &Path, sha: &str) -> anyhow::Result<bool> {
    let (target, sha) = (path(blobs_dir, sha), sha.to_string());
    tokio::task::spawn_blocking(move || match spielstand_core::pack::sha256_file(&target) {
        Ok(found) => Ok(found == sha),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    })
    .await?
}

/// Copies a package into the store. It gets its name only once it is whole and on the disk, so
/// an interrupted copy never passes for a package.
pub async fn store_file(blobs_dir: &Path, file: &Path, sha: &str) -> anyhow::Result<PathBuf> {
    let target = path(blobs_dir, sha);
    if holds(blobs_dir, sha).await? {
        return Ok(target);
    }
    let (file, to) = (file.to_path_buf(), target.clone());
    tokio::task::spawn_blocking(move || {
        let dir = to.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        std::io::copy(&mut std::fs::File::open(&file)?, &mut tmp)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&to)?;
        anyhow::Ok(())
    })
    .await??;
    Ok(target)
}
