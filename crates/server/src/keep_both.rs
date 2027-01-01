//! "Keep both": one new version with every file from the side of the conflict that changed it
//! since the common ancestor. Only on the person's explicit choice, never on its own: some games
//! keep one file over all their slots, and such a merge may not fit together. The head moves to
//! it by compare-and-swap from what the chooser showed; both sides stay versions.

use std::path::{Path, PathBuf};

use chrono::Utc;
use spielstand_core::{
    compare::{self, Side},
    new_version_id,
    pack::{self, Source},
    portable,
};
use spielstand_protocol::{ErrorCode, FileEntry, SeenState, Trigger, VersionMeta};

use crate::{
    app::AppState,
    blobs, conflicts, db,
    error::{ApiResult, AppError},
    leftovers,
    versions::{self, NewVersion},
};

/// The author of versions the server makes; shown as the device of a merged version.
pub const DEVICE: &str = "spielstand";

fn refused(reason: &str) -> AppError {
    AppError::refused(
        ErrorCode::KeepBothImpossible,
        format!("both states cannot be kept: {reason}"),
    )
}

async fn side(state: &AppState, game: &str, id: &str) -> ApiResult<VersionMeta> {
    let meta = versions::meta(&state.db, id).await?.ok_or(AppError::NotFound)?;
    if meta.game != game {
        return Err(AppError::BadRequest("version belongs to another game".into()));
    }
    Ok(meta)
}

/// Writes the chosen files of both packages into one new package under `work`, by way of the disk:
/// two packages can be larger than the memory.
fn pack_merged(
    blobs_dir: &Path,
    work: &Path,
    head: &VersionMeta,
    branch: &VersionMeta,
    plan: &[(FileEntry, Side)],
) -> anyhow::Result<(pack::Packed, PathBuf)> {
    let dir = tempfile::tempdir_in(work)?;
    let unpack = |m: &VersionMeta, side: Side| {
        let to = dir.path().join(format!("{side:?}"));
        std::fs::create_dir(&to)?;
        let wanted: Vec<FileEntry> = (plan.iter().filter(|(_, s)| *s == side))
            .map(|(file, _)| file.clone())
            .collect();
        anyhow::Ok(pack::unpack_to(
            &blobs::path(blobs_dir, &m.blob_sha256),
            &m.files,
            &wanted,
            &to,
        )?)
    };
    let (from_head, from_branch) = (unpack(head, Side::Head)?, unpack(branch, Side::Branch)?);
    let sources: Vec<Source> = plan
        .iter()
        .map(|(file, side)| Source {
            portable: file.path.clone(),
            path: match side {
                Side::Head => from_head[&file.path].clone(),
                Side::Branch => from_branch[&file.path].clone(),
            },
        })
        .collect();
    let out = work.join(format!("{}.tar.zst", uuid::Uuid::new_v4()));
    let packed = pack::pack(&sources, &out)?;
    let planned: Vec<FileEntry> = plan.iter().map(|(f, _)| f.clone()).collect();
    anyhow::ensure!(
        packed.content_hash == pack::content_hash(&planned),
        "the merged package does not hold the planned files"
    );
    Ok((packed, out))
}

async fn ensure_device(state: &AppState) -> anyhow::Result<()> {
    sqlx::query("INSERT OR IGNORE INTO devices (id, name, created_at) VALUES (?, 'Spielstand', ?)")
        .bind(DEVICE)
        .bind(db::now())
        .execute(&state.db)
        .await?;
    Ok(())
}

/// The prefix the merged version names: of the side with files in it. The other one may have reached the
/// home's documents through the link of a prefix that holds none of them.
fn prefix_of_merged(head: &VersionMeta, branch: &VersionMeta) -> Option<String> {
    let in_prefix = |side: &&VersionMeta| side.files.iter().any(|f| portable::is_in_prefix(&f.path));
    let sides = [head, branch];
    let named = |side: &VersionMeta| side.prefix.clone();
    let with_files = sides.into_iter().filter(in_prefix).find_map(named);
    with_files.or_else(|| sides.into_iter().find_map(named))
}

/// Keeps both sides of `game`'s conflict, as the chooser showed it in `seen`, in a new head.
pub async fn keep_both(state: &AppState, game: &str, seen: &SeenState) -> ApiResult<String> {
    let (Some(head_id), [branch_id]) = (seen.head.as_deref(), seen.open_branches.as_slice()) else {
        return Err(refused("it needs exactly two states"));
    };
    let (head, branch) = (
        side(state, game, head_id).await?,
        side(state, game, branch_id).await?,
    );
    let ancestor = conflicts::ancestor_files(state, game, &[head_id, branch_id])
        .await?
        .ok_or_else(|| refused("their common ancestor is not known"))?;
    let plan = compare::merge(&ancestor, &head.files, &branch.files)
        .ok_or_else(|| refused("a file was changed on both sides, or one side changed nothing"))?;

    let (blobs_dir, work) = (state.settings.blobs_dir(), state.settings.tmp_dir());
    let (h, b) = (head.clone(), branch.clone());
    let (packed, out) =
        tokio::task::spawn_blocking(move || pack_merged(&blobs_dir, &work, &h, &b, &plan)).await??;
    leftovers::claim(&state.db, &packed.blob_sha256).await?;
    let stored = blobs::store_file(&state.settings.blobs_dir(), &out, &packed.blob_sha256).await;
    let _ = tokio::fs::remove_file(&out).await;
    stored?;
    ensure_device(state).await?;
    let meta = VersionMeta {
        id: new_version_id(Utc::now()),
        game: game.to_string(),
        parent: Some(head.id.clone()),
        merged_from: Some(branch.id.clone()),
        device: DEVICE.to_string(),
        created_at: Utc::now(),
        trigger: Trigger::Manual,
        session_seconds: None,
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: prefix_of_merged(&head, &branch),
        title: head.title.clone().or(branch.title.clone()),
    };
    let version = NewVersion {
        meta,
        pinned: false,
        label: None,
    };
    if let Err(e) = versions::insert_as_head(state, &version, seen).await {
        // A package no version names is not kept.
        let sha = &version.meta.blob_sha256;
        let _ = blobs::remove_unused(&state.db, &state.settings.blobs_dir(), sha).await;
        return Err(e);
    }
    Ok(version.meta.id)
}
