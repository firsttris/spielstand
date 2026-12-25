//! What a crash, a cancelled request or a refused version leaves on the disk: packages no version
//! names, and temporary files.
//!
//! A package goes only after no version named it for `gc::TRASH_DAYS`. Until then it could be one
//! whose version is just being stored, or the database an older copy that lost the version.
//! Whoever stores a package claims it first, so one that lay unused is counted from the start
//! again; and each is looked up and removed under the database's write lock, under which
//! `versions` stores a version and checks that its package is there. A version in the trash still
//! names its package.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use spielstand_core::stamp::Stamp;

use crate::{app::AppState, blobs, db, gc::TRASH_DAYS, settings::Settings};

/// Temporary files nobody touched for this long are leftovers. An import or a restore on the
/// command line may be at work next to the server, so not everything there when it starts is.
const TEMPORARY_DAYS: i64 = 7;

/// The package `sha` is about to get a version, whether the store holds it already or not. To be
/// called before the store is asked for it.
pub async fn claim(db: &db::Db, sha: &str) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM unused_packages WHERE sha256 = ?")
        .bind(sha)
        .execute(db)
        .await?;
    Ok(())
}

/// Removes what at `now` is left over for long enough; returns how many packages went.
pub async fn sweep(state: &AppState, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let settings = state.settings.clone();
    tokio::task::spawn_blocking(move || {
        let cutoff = now - Duration::days(TEMPORARY_DAYS);
        temporary(&settings)
            .iter()
            .filter(|path| untouched_since(path, cutoff))
            .for_each(|path| remove_any(path));
    })
    .await?;
    remove_unused_packages(state, now).await
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|found| found.flatten().map(|e| e.path()).collect())
        .unwrap_or_default()
}

/// Everything in `tmp/`, the working folder of a restore next to it, packages whose copy into the
/// store was cut off, and the copies of remote backup folders in `import/`. A person may have put
/// a backup of their own there to import it.
fn temporary(settings: &Settings) -> Vec<PathBuf> {
    let named = |dir: &Path, ours: fn(&str) -> bool| {
        entries(dir)
            .into_iter()
            .filter(move |path| path.file_name().and_then(|n| n.to_str()).is_some_and(ours))
    };
    let store = entries(&settings.blobs_dir());
    named(&settings.data_dir, by_tempfile)
        .chain(entries(&settings.tmp_dir()))
        .chain(store.iter().flat_map(|dir| named(dir, by_tempfile)))
        .chain(named(&settings.import_dir(), |name| {
            by_tempfile(name) || is_import_time(name)
        }))
        .collect()
}

fn by_tempfile(name: &str) -> bool {
    name.starts_with(".tmp")
}

/// Older versions of the server named such a copy by the time: `20261017092958`.
fn is_import_time(name: &str) -> bool {
    name.len() == 14 && name.bytes().all(|b| b.is_ascii_digit())
}

/// By the time of the last change of anything in it. That one is the system's; a copy by rclone
/// gives a file the modification time it had at its source.
fn untouched_since(path: &Path, cutoff: DateTime<Utc>) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    // A stamp is of what a link leads to; a link itself has the time it was made.
    let changed = match meta.is_symlink() {
        true => meta.modified().ok(),
        false => Stamp::of(path).ok().map(|s| s.changed()),
    };
    changed.is_some_and(|at| DateTime::<Utc>::from(at) < cutoff)
        && (!meta.is_dir()
            || std::fs::read_dir(path).is_ok_and(|mut found| {
                found.all(|entry| entry.is_ok_and(|e| untouched_since(&e.path(), cutoff)))
            }))
}

fn remove_any(path: &Path) {
    let removed = match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        _ => std::fs::remove_file(path),
    };
    if let Err(e) = removed {
        tracing::warn!("leftovers: {}: {e}", path.display());
    }
}

/// The hashes of the packages in the store, by the files that lie where `blobs::path` puts them;
/// any other file there is not ours to remove.
fn stored(blobs_dir: &Path) -> Vec<String> {
    entries(blobs_dir)
        .iter()
        .flat_map(|dir| entries(dir))
        .filter_map(|file| {
            let sha = file.file_name()?.to_str()?.strip_suffix(".tar.zst")?.to_string();
            (sha.len() == 64 && file == blobs::path(blobs_dir, &sha)).then_some(sha)
        })
        .collect()
}

async fn remove_unused_packages(state: &AppState, now: DateTime<Utc>) -> anyhow::Result<usize> {
    let blobs_dir = state.settings.blobs_dir();
    let listed = blobs_dir.clone();
    let stored = tokio::task::spawn_blocking(move || stored(&listed)).await?;
    note_unused(&state.db, &stored, now).await?;
    let cutoff = db::ts(now - Duration::days(TRASH_DAYS));
    let due: Vec<(String,)> = sqlx::query_as("SELECT sha256 FROM unused_packages WHERE since < ?")
        .bind(&cutoff)
        .fetch_all(&state.db)
        .await?;
    let mut removed = 0;
    for (sha,) in &due {
        removed += usize::from(remove_if_unused(&state.db, &blobs_dir, sha, &cutoff).await?);
    }
    Ok(removed)
}

/// Notes the packages of `stored` no version names, and forgets those one names again or that are
/// gone.
async fn note_unused(db: &db::Db, stored: &[String], now: DateTime<Utc>) -> anyhow::Result<()> {
    let stored = serde_json::to_string(stored)?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query(
        "DELETE FROM unused_packages WHERE sha256 IN (SELECT blob_sha256 FROM versions)
           OR sha256 NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(&stored)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT OR IGNORE INTO unused_packages (sha256, since) SELECT value, ? FROM json_each(?)
           WHERE value NOT IN (SELECT blob_sha256 FROM versions)",
    )
    .bind(db::ts(now))
    .bind(&stored)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Removes the package `sha` if it still is unused since before `cutoff`.
async fn remove_if_unused(db: &db::Db, blobs_dir: &Path, sha: &str, cutoff: &str) -> anyhow::Result<bool> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let unused = sqlx::query(
        "DELETE FROM unused_packages WHERE sha256 = ? AND since < ?
           AND NOT EXISTS (SELECT 1 FROM versions WHERE blob_sha256 = ?)",
    )
    .bind(sha)
    .bind(cutoff)
    .bind(sha)
    .execute(&mut *tx)
    .await?;
    if unused.rows_affected() == 0 {
        return Ok(false);
    }
    // Not async: were this cancelled while the file is being removed, the lock would end first.
    if let Err(e) = std::fs::remove_file(blobs::path(blobs_dir, sha)) {
        tracing::warn!("leftovers: package {sha}: {e}");
        return Ok(false);
    }
    tx.commit().await?;
    Ok(true)
}
