//! Stable snapshot attempts and bounded retries. The caller owns the per-game lock.

use std::{fmt, time::Duration};

use chrono::Utc;
use spielstand_core::{
    pack::{self, PackError, Packed},
    stamp::Stamp,
};
use spielstand_protocol::{Trigger, VersionMeta};

use crate::{
    anchored,
    config::Dirs,
    disk::{self, Found},
    engine::Scanner,
    file_names::FileNames,
    flush, minor,
    origin::{self, Here, Origins},
    store::{Base, Store},
};

#[derive(Debug)]
pub struct UnstableSnapshot {
    pub(crate) game: String,
}

impl fmt::Display for UnstableSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: save files changed during backup; try again later",
            self.game
        )
    }
}

impl std::error::Error for UnstableSnapshot {}

#[derive(Clone, Copy)]
enum Phase {
    Read,
    Packed,
}

struct Request<'a> {
    dirs: &'a Dirs,
    store: &'a Store,
    scanner: &'a dyn Scanner,
    device: &'a str,
    game: &'a str,
    trigger: Trigger,
    seconds: Option<u64>,
}

struct Captured {
    /// The state it follows on, if any.
    base: Option<Base>,
    packed: Packed,
    blob: tempfile::TempPath,
    found: Found,
}

fn verify(
    scanner: &dyn Scanner,
    game: &str,
    names: &FileNames,
    before: &Found,
    stamps: &[Stamp],
) -> anyhow::Result<()> {
    pack::check_sources(&before.sources, stamps)?;
    let after = disk::fresh(scanner, game, names)?;
    let mapping = |found: &Found| {
        found
            .sources
            .iter()
            .map(|s| (s.portable.clone(), s.path.clone()))
            .collect::<std::collections::BTreeSet<_>>()
    };
    // Scanner order is irrelevant; portable mappings and the selected prefix are not.
    if mapping(before) != mapping(&after) || before.prefix != after.prefix {
        return Err(PackError::SourceChanged("file set".into()).into());
    }
    pack::check_sources(&before.sources, stamps)?;
    Ok(())
}

/// A backup before a load, or one a person asked for, is made also when only side files changed
/// (see `minor`): what is on the disk is about to go, or meant as it is.
fn keeps_everything(trigger: Trigger) -> bool {
    !matches!(trigger, Trigger::Session | Trigger::Interim | Trigger::CatchUp)
}

async fn attempt(request: &Request<'_>, mut hook: impl FnMut(Phase)) -> anyhow::Result<Option<Captured>> {
    let names = request.store.file_names(request.game).await?;
    let before = disk::fresh(request.scanner, request.game, &names)?;
    let stamps = pack::fingerprints(&before.sources)?;
    let files = pack::describe(&before.sources);
    hook(Phase::Read);
    verify(request.scanner, request.game, &names, &before, &stamps)?;
    let files = files?;
    let content_hash = (!files.is_empty()).then(|| pack::content_hash(&files));
    let here = Here {
        scanner: request.scanner,
        game: request.game,
        sources: &before.sources,
        place: before.prefix.as_deref(),
        content_hash: content_hash.as_deref(),
    };
    let base = origin::base_of(request.store, here, request.store.base(request.game).await?).await?;
    if files.is_empty() || base.as_ref().map(|b| &b.content_hash) == content_hash.as_ref() {
        return Ok(None);
    }
    if let Some(base) = base.as_ref().filter(|_| !keeps_everything(request.trigger))
        && minor::holds_base(request.dirs, request.store, base, &files).await?
    {
        return Ok(None);
    }
    tokio::fs::create_dir_all(request.dirs.outbox()).await?;
    let tmp = tempfile::NamedTempFile::new_in(request.dirs.outbox())?.into_temp_path();
    let sources = before.sources.clone();
    let (packed, blob) = tokio::task::spawn_blocking(move || {
        // Keep ownership of the temporary path in the blocking task so cancellation cannot
        // leave an archive behind after its future has been dropped.
        pack::pack(&sources, &tmp).map(|packed| (packed, tmp))
    })
    .await??;
    hook(Phase::Packed);
    verify(request.scanner, request.game, &names, &before, &stamps)?;
    if base
        .as_ref()
        .is_some_and(|b| b.content_hash == packed.content_hash)
    {
        return Ok(None);
    }
    Ok(Some(Captured {
        base,
        packed,
        blob,
        found: before,
    }))
}

/// Packs the disk into the outbox and makes it the base. `None` means no saves or unchanged
/// content (but for side files, see [`keeps_everything`]); exhausted instability is an error so a required safety snapshot cannot be skipped.
pub async fn snapshot(
    dirs: &Dirs,
    store: &Store,
    scanner: &dyn Scanner,
    device: &str,
    game: &str,
    trigger: Trigger,
    session_seconds: Option<u64>,
) -> anyhow::Result<Option<VersionMeta>> {
    take(
        Request {
            dirs,
            store,
            scanner,
            device,
            game,
            trigger,
            seconds: session_seconds,
        },
        |_, _| {},
    )
    .await
}

async fn take(
    request: Request<'_>,
    mut hook: impl FnMut(usize, Phase),
) -> anyhow::Result<Option<VersionMeta>> {
    for n in 0..3 {
        if n > 0 {
            tokio::time::sleep(Duration::from_millis(250 * n as u64)).await;
        }
        match attempt(&request, |phase| hook(n, phase)).await {
            Ok(Some(capture)) => return record(&request, capture).await.map(Some),
            Ok(None) => return Ok(None),
            Err(e) if matches!(e.downcast_ref::<PackError>(), Some(PackError::SourceChanged(_))) => {
                tracing::debug!(game = request.game, attempt = n + 1, "snapshot source changed");
            }
            Err(e) => return Err(e),
        }
    }
    Err(UnstableSnapshot {
        game: request.game.into(),
    }
    .into())
}

async fn record(request: &Request<'_>, capture: Captured) -> anyhow::Result<VersionMeta> {
    let Captured {
        base,
        packed,
        blob,
        found,
    } = capture;
    let now = Utc::now();
    let id = spielstand_core::new_version_id(now);
    let prefix_hint = found
        .prefix
        .as_deref()
        .filter(|_| crate::emulators::title_id(request.game).is_none())
        .map(|p| anchored::portable_path(p, &request.scanner.anchors()));
    let meta = VersionMeta {
        id: id.clone(),
        game: request.game.into(),
        // An empty version: based on nothing the server knows (a refused package, see
        // Store::forget_refused)
        parent: base.map(|b| b.version).filter(|v| !v.is_empty()),
        device: request.device.into(),
        created_at: now,
        trigger: request.trigger,
        session_seconds: request.seconds,
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: prefix_hint,
        title: request.scanner.title(request.game),
        merged_from: None,
    };
    let target = request.dirs.outbox().join(format!("{id}.tar.zst"));
    blob.persist(&target)?;
    // The file before the row that names it, also after a power cut.
    flush::file(&target)?;
    flush::folder(&request.dirs.outbox())?;
    if let Err(e) = request.store.record(&meta, &target).await {
        let _ = tokio::fs::remove_file(&target).await;
        return Err(e);
    }
    let origins = Origins::of(
        request.scanner,
        request.game,
        &found.sources,
        found.prefix.as_deref(),
    );
    request
        .store
        .set_origins(request.game, &meta.id, &origins)
        .await?;
    Ok(meta)
}

#[cfg(test)]
mod tests;
