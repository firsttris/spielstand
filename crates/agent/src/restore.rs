//! Loading a version onto this PC's disk: the only way the agent changes a save. Keeps what was
//! there as a version first; see `gate` for when it writes at all.

use std::path::{Path, PathBuf};

use spielstand_core::{minor::same_saves, pack};
use spielstand_protocol::{FileEntry, GameProblem, Trigger, VersionMeta};

use crate::{
    agent::Agent,
    client::Refused,
    file_names::FileNames,
    gate::{self, Refusal},
    journal, minor, say,
    status::Work,
    store::Base,
    sync::Mode,
    unclear::{self, Unclear},
    write::{self, Before, Disk, Package},
};

/// Why a version is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause<'a> {
    /// The person chose it: what the disk holds then is backed up, whatever it is.
    Chosen,
    /// Only the server moved on. A disk that changed after all is another case to decide.
    FastForward,
    /// These files were on the disk, and differ from the state to load (or the one before it) in
    /// nothing to choose between (see `minor`): kept as a version, but not as this PC's state.
    Minor(&'a [FileEntry]),
}

/// How often a load that was chosen begins again when the saves change meanwhile.
const ATTEMPTS: usize = 3;

/// The server has no such version.
fn is_gone(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Refused>().is_some_and(|r| r.status == 404)
}

impl Agent {
    /// Loads version `id` onto the disk, keeping what was there as a version first. Refused
    /// ([`Refusal`]) while the game runs.
    pub async fn restore_version(&self, game: &str, id: &str) -> anyhow::Result<()> {
        let _working = self.lock_game(game, Mode::Manual).await?;
        self.load(game, id, Mode::Manual, Cause::Chosen).await
    }

    /// [`Agent::restore_version`] for a flow that holds the game's lock already.
    pub(crate) async fn load(
        &self,
        game: &str,
        id: &str,
        mode: Mode,
        cause: Cause<'_>,
    ) -> anyhow::Result<()> {
        self.check_goes_by(game)?;
        self.check_not_running(game, mode).await?;
        self.look_at_prefixes().await;
        let meta = self.client.meta(id).await?;
        anyhow::ensure!(meta.game == game, "version {id} belongs to {}", meta.game);
        let prefix = match self.place_for(game, &meta) {
            Ok(p) => p,
            Err(problem) => {
                self.set_problem(game, Some(problem.clone()));
                return Err(Unclear(problem).into());
            }
        };
        let _loading = self.status.busy(Work::Load(game.to_string()));
        let blob = self.blob_for(&meta).await?;
        let mut left = ATTEMPTS;
        let mut set_aside = vec![];
        let written = loop {
            left -= 1;
            let written = self
                .back_up_and_write(&meta, &blob, prefix.as_deref(), (mode, cause), &mut set_aside)
                .await;
            let changed = written
                .as_ref()
                .is_err_and(|e| gate::refusal(e) == Some(Refusal::Changed));
            if !changed || cause != Cause::Chosen || left == 0 {
                break written;
            }
        };
        if let Err(e) = written {
            // Otherwise the load is not over: `settle` ends it, and the choice stands. What is minor
            // stays so without the load.
            if cause == Cause::Chosen && matches!(journal::read(&self.dirs, game), Ok(None)) {
                self.store.take_up_again(&set_aside).await?;
            }
            // Nothing is wrong with a game that runs.
            if gate::refusal(&e).is_none() {
                let failed = || GameProblem::Failed {
                    message: format!("{e:#}"),
                };
                self.set_problem(game, Some(unclear::problem_of(&e).unwrap_or_else(failed)));
            }
            return Err(e);
        }
        self.loaded(&meta).await
    }

    /// Its saves are those of another game now, and that one's state would not be kept before a load.
    fn check_goes_by(&self, game: &str) -> anyhow::Result<()> {
        let key = self.scanner.goes_by(game);
        anyhow::ensure!(
            key == game,
            say!(
                "das Spiel heißt jetzt „{key}“ und hat dort eigene Stände; lade einen von dort",
                "the game is called “{key}” now and has states of its own there; load one of those"
            )
        );
        Ok(())
    }

    async fn back_up_and_write(
        &self,
        meta: &VersionMeta,
        blob: &Path,
        prefix: Option<&Path>,
        (mode, cause): (Mode, Cause<'_>),
        set_aside: &mut Vec<String>,
    ) -> anyhow::Result<()> {
        let game = &meta.game;
        let made = self.snapshot(game, Trigger::BeforeRestore, None).await?;
        if made.is_some() && cause == Cause::FastForward {
            return Err(Refusal::Changed.into());
        }
        if let Cause::Minor(decided) = cause
            && !self.is_still(game, made.as_ref(), decided).await?
        {
            return Err(Refusal::Changed.into());
        }
        let previous = match made {
            Some(meta) => Some(meta),
            None => match self.base_version(game, cause).await {
                Err(e) if is_gone(&e) => {
                    Some(self.record_anew(game, Trigger::BeforeRestore).await?.ok_or(e)?)
                }
                version => version?,
            },
        };
        let content_hash = self.store.base(game).await?.map(|b| b.content_hash);
        // Until the base says what the disk holds, this process does not stop on its own.
        let writing = self.writes.clone().read_owned().await;
        if cause != Cause::FastForward {
            // Before the files change: it can be sent at any moment, also by another process. But not
            // before this process is sure to go on with the load.
            set_aside.extend(self.store.set_aside(game).await?);
        }
        let agent = self.clone();
        let base = Base {
            version: meta.id.clone(),
            content_hash: meta.content_hash.clone(),
        };
        let names = FileNames::of(meta);
        let (meta, blob, prefix) = (meta.clone(), blob.to_path_buf(), prefix.map(Path::to_path_buf));
        let (origins, writing) = tokio::task::spawn_blocking(move || {
            let disk = Disk {
                dirs: &agent.dirs,
                scanner: agent.scanner.as_ref(),
                prefix: prefix.as_deref(),
            };
            let before = Before {
                content_hash: content_hash.as_deref(),
                version: previous.as_ref(),
                package: &|version| agent.package_of(&version.id),
            };
            let new = Package {
                meta: &meta,
                blob: &blob,
            };
            write::write_or_roll_back(disk, new, &before, || agent.turn_to_write(&meta.game, mode))
                .map(|origins| (origins, writing))
        })
        .await??;
        self.store.hold(game, &base, &names).await?;
        self.store.set_origins(game, &base.version, &origins).await?;
        drop(writing);
        if let Err(e) = journal::remove(&self.dirs, game) {
            tracing::warn!("{game}: keeping the record of a finished load: {e:#}");
        }
        Ok(())
    }

    /// The saves are those in `decided`; `made` is the version just made of them, if they had changed.
    async fn is_still(
        &self,
        game: &str,
        made: Option<&VersionMeta>,
        decided: &[FileEntry],
    ) -> anyhow::Result<bool> {
        if let Some(made) = made {
            return Ok(same_saves(&made.files, decided));
        }
        let base = self.store.base(game).await?;
        Ok(base.is_some_and(|b| b.content_hash == pack::content_hash(decided)))
    }

    /// The disk holds a version the server removed, not knowing that it is in use here (the load of
    /// it was never reported, or the server was rebuilt). It is a version again, and no more than kept:
    /// this PC only followed the others with it. `None`: there are no saves; the game has no base
    /// then, and the next flow treats it like one that is new here.
    pub(crate) async fn record_anew(
        &self,
        game: &str,
        trigger: Trigger,
    ) -> anyhow::Result<Option<VersionMeta>> {
        let Some(gone) = self.store.base(game).await? else {
            return Ok(None);
        };
        tracing::warn!("{game}: the server does not have {} any more", gone.version);
        self.store.forget_base(game, &gone.version).await?;
        let made = self.snapshot(game, trigger, None).await?;
        if let Some(meta) = &made {
            let is_it = meta.content_hash == gone.content_hash
                || minor::holds_base(&self.dirs, &self.store, &gone, &meta.files).await?;
            anyhow::ensure!(is_it, Refusal::Changed);
            self.store.set_aside_version(&meta.id).await?;
        }
        Ok(made)
    }

    async fn loaded(&self, meta: &VersionMeta) -> anyhow::Result<()> {
        self.set_problem(&meta.game, None);
        self.places_changed.notify_one();
        if let Err(e) = self.client.report_base(&meta.game, &meta.id).await {
            tracing::warn!("report base: {e:#}");
        }
        self.send_of(&meta.game).await;
        Ok(())
    }

    /// The package of a version this PC made: in the outbox until it is sent.
    pub(crate) fn package_of(&self, id: &str) -> PathBuf {
        let name = format!("{id}.tar.zst");
        [self.dirs.outbox(), self.dirs.outbox().join("rejected")]
            .into_iter()
            .map(|dir| dir.join(&name))
            .find(|p| p.exists())
            .unwrap_or_else(|| self.cached(id))
    }

    /// The game's base, the state to put back if writing fails, with its package on this PC.
    async fn base_version(&self, game: &str, cause: Cause<'_>) -> anyhow::Result<Option<VersionMeta>> {
        // An empty version: based on nothing the server knows (see `Store::forget_refused`)
        let Some(base) = self.store.base(game).await?.filter(|b| !b.version.is_empty()) else {
            return Ok(None);
        };
        let pending = self.store.pending().await?;
        if let Some(p) = pending.into_iter().find(|p| p.meta.id == base.version) {
            return Ok(Some(p.meta));
        }
        let meta = self.client.meta(&base.version).await?;
        if cause != Cause::FastForward {
            // A rebuilt server does not know what this PC holds, and may have it in the trash: that
            // takes it out again, before the last disk with it gets other saves.
            self.client.report_base(game, &base.version).await?;
        }
        self.blob_for(&meta).await?;
        Ok(Some(meta))
    }
}
