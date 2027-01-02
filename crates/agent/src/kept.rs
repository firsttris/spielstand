//! Versions this PC has the package of, with what they hold. The server is the one that keeps them,
//! but it can lose its data and be rebuilt from a mirror that ends earlier. A state only this PC
//! still has is then sent again: the one on the disk by `lost`, the one it was played on or replaced
//! by here, from the cache, for as long as that has it (see `expiry`).
//!
//! Such a version is only kept: never the current state, never one to choose; unless it is what a
//! person loaded here and the disk still has. A version the server
//! removed is not sent again: it knows those ([`Standing::Gone`]).

use std::{io, path::PathBuf};

use spielstand_core::pack;
use spielstand_protocol::VersionMeta;

use crate::{agent::Agent, client::Standing, config::Dirs};

fn note_of(dirs: &Dirs, id: &str) -> PathBuf {
    dirs.cached_versions().join(format!("{id}.json"))
}

fn write_note(dirs: &Dirs, meta: &VersionMeta) -> io::Result<()> {
    let (note, new) = (
        note_of(dirs, &meta.id),
        dirs.cached_versions().join(format!("{}.new", meta.id)),
    );
    std::fs::create_dir_all(dirs.cached_versions())?;
    std::fs::write(&new, serde_json::to_vec(meta)?)?;
    std::fs::rename(&new, &note)
}

/// What version `id` holds, if that is noted here.
pub(crate) fn noted(dirs: &Dirs, id: &str) -> Option<VersionMeta> {
    let json = std::fs::read(note_of(dirs, id)).ok()?;
    serde_json::from_slice::<VersionMeta>(&json)
        .ok()
        .filter(|m| m.id == id)
}

/// The package of version `id` is gone from the cache.
pub(crate) fn forget(dirs: &Dirs, id: &str) {
    if let Err(e) = std::fs::remove_file(note_of(dirs, id)) {
        tracing::debug!("{id}: its note stays: {e}");
    }
}

/// What is on the disk now instead of a version that was its state.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReplacedBy {
    /// Nothing, if it is still the game's base.
    Nothing,
    /// Another program put something else there; the base does not say so yet.
    AnotherProgram,
}

impl Agent {
    /// Notes what the package of `meta` in the cache holds. Without the note it cannot be sent again,
    /// which is no reason to stop.
    pub(crate) fn note_kept(&self, meta: &VersionMeta) {
        if let Err(e) = write_note(&self.dirs, meta) {
            tracing::warn!("{}: what {} holds is not noted: {e}", meta.game, meta.id);
        }
    }

    /// Version `id` of `game`, if its package is here whole and the server never had it.
    async fn lost_but_kept(&self, game: &str, id: &str) -> anyhow::Result<Option<VersionMeta>> {
        let Some(meta) = noted(&self.dirs, id).filter(|m| m.game == game) else {
            return Ok(None);
        };
        if self.client.standing(id).await? != Standing::NeverKnown {
            return Ok(None);
        }
        let package = self.cached(id);
        let sha = tokio::task::spawn_blocking(move || pack::sha256_file(&package)).await?;
        Ok(sha.is_ok_and(|sha| sha == meta.blob_sha256).then_some(meta))
    }

    /// Version `id` of `game`, which the disk no longer holds, waits for its upload if the server lost
    /// it and it is kept here. Whether that is new.
    pub(crate) async fn send_if_lost(
        &self,
        game: &str,
        id: &str,
        replaced_by: ReplacedBy,
    ) -> anyhow::Result<bool> {
        if self.store.is_waiting(id).await? {
            return Ok(false);
        }
        let Some(meta) = self.lost_but_kept(game, id).await? else {
            return Ok(false);
        };
        tracing::warn!("{game}: the server never had {id}, sending it from the cache");
        let package = self.cached(id);
        // A person loaded it again, and only what it was exchanged for still waits: it is what this
        // PC has, not merely kept. Else the PC would take it for left behind, and go back. Also when it
        // was another version with the same saves: the server goes by what they hold.
        let base = self.store.base(game).await?;
        let is_loaded = base.is_some_and(|b| b.version == id || b.content_hash == meta.content_hash);
        match is_loaded && replaced_by == ReplacedBy::Nothing {
            true => self.store.enqueue(&meta, &package).await?,
            false => self.store.enqueue_set_aside(&meta, &package).await?,
        }
        Ok(true)
    }
}
