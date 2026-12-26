//! Sending what waits in the outbox. A game's versions go in the order they were made, so a
//! version arrives after its parent; what holds up one game does not hold up the others.
//!
//! A flow sends only its own game's versions, whose lock it holds. The whole outbox goes when the
//! server is found again and with every catch-up ([`Agent::flush`]).

use std::{collections::BTreeSet, future::Future, io, path::PathBuf, time::Duration};

use spielstand_protocol::{UploadManifest, UploadStatus, VersionMeta};

use crate::{agent::Agent, client::Refused, expiry, kept::ReplacedBy, status::Work, store::Pending};

/// How long one package may be on its way while a game waits for it to start; then it starts
/// with the state on the disk. Without a game waiting only silence ends a transfer.
pub const LAUNCH_TRANSFER: Duration = Duration::from_secs(600);

/// What became of the versions that waited.
#[derive(Debug, Default)]
pub struct Sent {
    /// The ones that arrived.
    pub done: Vec<(VersionMeta, UploadStatus)>,
    /// Why the first one that did not arrive did not. It still waits, with those of its game after
    /// it.
    pub failed: Option<anyhow::Error>,
}

impl Sent {
    /// What the server made of the newest version of `game` it got now.
    pub fn status_of(&self, game: &str) -> Option<UploadStatus> {
        self.done.iter().rfind(|(m, _)| m.game == game).map(|(_, s)| *s)
    }
}

/// What became of one version.
enum Try {
    Arrived(UploadStatus),
    /// Out of the outbox without arriving: its game's later versions point to its parent now.
    Dropped,
    /// Not tried yet: the version it was played on waits now too (see `kept`).
    Joined,
}

impl Agent {
    /// Sends everything in the outbox. A version that does not arrive holds back only the later
    /// ones of its game; the error is the first there was.
    pub async fn flush(&self) -> anyhow::Result<Vec<(VersionMeta, UploadStatus)>> {
        let sent = self.send(None).await;
        match sent.failed {
            Some(e) => Err(e),
            None => Ok(sent.done),
        }
    }

    /// Sends what waits of `game`, for a flow that holds the game's lock.
    pub(crate) async fn send_of(&self, game: &str) -> Sent {
        self.send(Some(game)).await
    }

    async fn send(&self, only: Option<&str>) -> Sent {
        let mut sent = Sent::default();
        if let Err(e) = self.send_waiting(only, &mut sent).await {
            sent.failed.get_or_insert(e);
        }
        self.refresh_status().await;
        sent
    }

    /// Fails when the outbox itself does.
    async fn send_waiting(&self, only: Option<&str>, sent: &mut Sent) -> anyhow::Result<()> {
        let mut held_up: BTreeSet<String> = BTreeSet::new();
        let mut queue = self.store.pending().await?.into_iter();
        while let Some(pending) = queue.next() {
            let game = pending.meta.game.clone();
            if only.is_some_and(|g| g != game) || held_up.contains(&game) {
                continue;
            }
            match self.send_one(&pending).await {
                Ok(Try::Arrived(status)) => sent.done.push((pending.meta, status)),
                // Read anew: the waiting versions of that game point to its parent now, or are more.
                Ok(Try::Dropped | Try::Joined) => queue = self.store.pending().await?.into_iter(),
                Err(e) => {
                    tracing::warn!(version = pending.meta.id, "{game}: not uploaded: {e:#}");
                    let gone = self.server_is_gone(&e).await;
                    held_up.insert(game);
                    sent.failed.get_or_insert(e);
                    if gone {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the other versions need not be tried: the server neither answered this one nor
    /// answers anything else, or does not know this PC. (A proxy may refuse, or cut off, only what
    /// is too large for it.)
    async fn server_is_gone(&self, e: &anyhow::Error) -> bool {
        match e.downcast_ref::<Refused>() {
            Some(refused) => refused.status == 401,
            None => !e.is::<io::Error>() && self.client.heads().await.is_err(),
        }
    }

    async fn send_one(&self, pending: &Pending) -> anyhow::Result<Try> {
        // Asked before the server has this one: from then on it knows the parent by name. Sent after it,
        // so that this one finds its place in the history as if the parent were lost for good.
        if let Some(parent) = &pending.meta.parent
            && self
                .send_if_lost(&pending.meta.game, parent, ReplacedBy::Nothing)
                .await?
        {
            return Ok(Try::Joined);
        }
        let _uploading = self.status.busy(Work::Upload(pending.meta.game.clone()));
        let Some(package) = self.package_to_send(pending)? else {
            // The row was kept but not the file (a power cut), or somebody removed it. The disk
            // is what is left of that state: the next snapshot packs it again.
            tracing::warn!(
                version = pending.meta.id,
                "{}: its package is gone, packing anew",
                pending.meta.game
            );
            self.store.forget_refused(&pending.meta).await?;
            return Ok(Try::Dropped);
        };
        // Asked right before: a load by hand may have set it aside since the outbox was read.
        let set_aside = self.store.is_set_aside(&pending.meta.id).await?;
        let manifest = UploadManifest {
            meta: pending.meta.clone(),
            set_aside,
        };
        let outcome = match self.in_time(self.client.upload(manifest, &package)).await {
            Ok(outcome) => outcome,
            Err(e) if is_invalid_package(&e) => {
                self.refused(pending, &e).await?;
                return Ok(Try::Dropped);
            }
            Err(e) => return Err(e),
        };
        tokio::fs::create_dir_all(self.dirs.cache()).await?;
        // Kept from now on, however long it waited here.
        expiry::keep(&pending.blob);
        let _ = tokio::fs::rename(&pending.blob, self.cached(&pending.meta.id)).await;
        self.note_kept(&pending.meta);
        self.arrived(&pending.meta, set_aside, outcome.head.as_deref())
            .await?;
        Ok(Try::Arrived(outcome.status))
    }

    /// Takes a version that arrived out of the outbox; `head` is the server's now. One that a
    /// person's load set aside while it was on its way stays: it is sent again, saying so.
    async fn arrived(&self, meta: &VersionMeta, set_aside: bool, head: Option<&str>) -> anyhow::Result<()> {
        if !set_aside {
            return self.store.confirmed_unless_set_aside(&meta.id).await;
        }
        let is_head = head == Some(meta.id.as_str());
        match self.store.base_and_unsent(&meta.game).await? {
            Some((base, false)) => self.goes_on_from(&base.version, meta, is_head).await?,
            // The load is not over yet; it sends this one once more at its end.
            _ if is_head => return Ok(()),
            _ => {}
        }
        self.store.confirmed(&meta.id).await
    }

    /// The version loaded instead of `left` is what counts, also when `left` arrived first without
    /// a word of that and became the current state or a second one.
    async fn goes_on_from(&self, loaded: &str, left: &VersionMeta, is_head: bool) -> anyhow::Result<()> {
        let told = async {
            if is_head {
                self.client.promote(loaded, Some(&left.id)).await?;
            }
            self.client.report_base(&left.game, loaded).await
        };
        match told.await {
            // It would not take it the next time either.
            Err(e) if e.is::<Refused>() => {
                tracing::warn!("{}: going on from {loaded}: {e:#}", left.game);
                Ok(())
            }
            told => told,
        }
    }

    /// Where the package of a waiting version is: in the cache or among the rejected ones already
    /// when a process ended right after it moved it there. `None` only if it is really gone, not
    /// if nobody can tell.
    fn package_to_send(&self, pending: &Pending) -> io::Result<Option<PathBuf>> {
        // In the order a package moves, so that one moved meanwhile is found.
        for place in [pending.blob.clone(), self.package_of(&pending.meta.id)] {
            if place.try_exists()? {
                return Ok(Some(place));
            }
        }
        Ok(None)
    }

    /// `transfer`, no longer than a game that is about to start waits for it.
    pub(crate) async fn in_time<T>(
        &self,
        transfer: impl Future<Output = anyhow::Result<T>>,
    ) -> anyhow::Result<T> {
        match self.transfer_limit {
            None => transfer.await,
            Some(limit) => tokio::time::timeout(limit, transfer)
                .await
                .map_err(|_| anyhow::anyhow!("not done in {} s, while a game waits", limit.as_secs()))?,
        }
    }

    /// The server refused a package as invalid (e.g. an older agent packed a save that changed
    /// meanwhile): it would be refused again, so it leaves the outbox for `outbox/rejected`,
    /// where nothing of it is lost for now (see `expiry`). The game's next snapshot packs its
    /// files anew ([`Store::forget_refused`](crate::store::Store::forget_refused)); a flow that
    /// holds the game's lock does it at once.
    async fn refused(&self, pending: &Pending, e: &anyhow::Error) -> anyhow::Result<()> {
        tracing::warn!(
            version = pending.meta.id,
            "{}: refused by the server, packing anew: {e:#}",
            pending.meta.game
        );
        let rejected = self.dirs.rejected();
        tokio::fs::create_dir_all(&rejected).await?;
        expiry::keep(&pending.blob);
        let _ = tokio::fs::rename(
            &pending.blob,
            rejected.join(format!("{}.tar.zst", pending.meta.id)),
        )
        .await;
        let _ = tokio::fs::write(
            rejected.join(format!("{}.json", pending.meta.id)),
            serde_json::to_vec_pretty(&pending.meta)?,
        )
        .await;
        self.store.forget_refused(&pending.meta).await
    }
}

/// The server answered 400: this package will never be accepted as it is.
fn is_invalid_package(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Refused>().is_some_and(|r| r.status == 400)
}
