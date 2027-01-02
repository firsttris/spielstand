//! Differences that leave nothing to decide (see `core::minor`): side files such as a log, which are
//! no new state, and settings, for which nobody is asked to choose between two states.

use spielstand_core::minor::{same_progress, same_saves};
use spielstand_protocol::FileEntry;

use crate::{
    agent::Agent,
    config::Dirs,
    disk::DiskState,
    kept,
    store::{Base, Store},
};

/// What version `id` holds, if this PC has it or noted it.
async fn files_here(dirs: &Dirs, store: &Store, id: &str) -> anyhow::Result<Option<Vec<FileEntry>>> {
    if let Some(meta) = kept::noted(dirs, id) {
        return Ok(Some(meta.files));
    }
    let waiting = store.pending().await?.into_iter().find(|p| p.meta.id == id);
    Ok(waiting.map(|p| p.meta.files))
}

/// `files` are the saves of `base`, by what this PC knows without the server.
pub(crate) async fn holds_base(
    dirs: &Dirs,
    store: &Store,
    base: &Base,
    files: &[FileEntry],
) -> anyhow::Result<bool> {
    // An empty hash: the disk was never packed as that version (`Store::forget_refused`).
    if base.version.is_empty() || base.content_hash.is_empty() {
        return Ok(false);
    }
    let of_base = files_here(dirs, store, &base.version).await?;
    Ok(of_base.is_some_and(|of_base| same_saves(&of_base, files)))
}

impl Agent {
    async fn files_of(&self, id: &str) -> anyhow::Result<Vec<FileEntry>> {
        match files_here(&self.dirs, &self.store, id).await? {
            Some(files) => Ok(files),
            None => Ok(self.client.meta(id).await?.files),
        }
    }

    /// `disk` under the content hash of `base` if only side files changed since: to a decision it is
    /// unchanged. Not if it is the current state (`head_hash`) already.
    pub(crate) async fn without_side_changes(
        &self,
        game: &str,
        base: Option<&Base>,
        head_hash: Option<&str>,
        disk: DiskState,
    ) -> DiskState {
        let hash = disk.content_hash.as_deref();
        let changed =
            |b: &&Base| hash.is_some() && hash != Some(b.content_hash.as_str()) && hash != head_hash;
        let packed = |b: &&Base| !b.version.is_empty() && !b.content_hash.is_empty();
        let Some(base) = base.filter(packed).filter(changed) else {
            return disk;
        };
        match self.files_of(&base.version).await {
            Ok(files) if same_saves(&files, &disk.files) => DiskState {
                content_hash: Some(base.content_hash.clone()),
                ..disk
            },
            Ok(_) => disk,
            Err(e) => {
                tracing::debug!("{game}: what {} holds: {e:#}", base.version);
                disk
            }
        }
    }

    /// `files` differ from `version` in nothing a person would have to choose between.
    pub(crate) async fn is_same_progress(&self, game: &str, files: &[FileEntry], version: &str) -> bool {
        match self.files_of(version).await {
            Ok(others) => same_progress(files, &others, |path| self.scanner.is_config(game, path)),
            Err(e) => {
                tracing::warn!("{game}: what {version} holds: {e:#}");
                false
            }
        }
    }
}
