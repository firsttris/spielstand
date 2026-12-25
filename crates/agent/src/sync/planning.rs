//! What to do about a game, from its disk, its base and what the server says.

use spielstand_core::{
    decide::{Local, Remote},
    plan::{self, Known, Plan, SyncMode},
};

use crate::{
    agent::Agent,
    client::Refused,
    disk,
    lang::pick,
    origin::{self, Here},
    say,
    store::Base,
};

use super::Asked;

impl Agent {
    /// Whether what is on the disk follows on `base`; if not, the game has no base any more.
    pub(super) async fn follows(
        &self,
        game: &str,
        base: &Base,
        disk: &disk::DiskState,
    ) -> anyhow::Result<bool> {
        let here = Here {
            scanner: self.scanner.as_ref(),
            game,
            sources: &disk.sources,
            place: disk.prefix.as_deref(),
            content_hash: disk.content_hash.as_deref(),
        };
        let known = origin::base_of(&self.store, here, Some(base.clone())).await;
        if let Err(e) = &known {
            self.backup_failed(game, e);
        }
        Ok(known?.is_some())
    }

    /// The plan for a disk with content `disk`, after asking the server whether it knows it.
    pub(super) async fn plan(
        &self,
        game: &str,
        asked: Asked<'_>,
        disk: Option<&str>,
        save_mode: SyncMode,
    ) -> anyhow::Result<Plan> {
        let base = asked.base.map(|(b, _)| b);
        let head = asked.heads.heads.get(game);
        let known = match disk.filter(|d| Some(*d) != base.map(|b| b.content_hash.as_str())) {
            Some(hash) => Some(
                self.client
                    .known(game, hash, base.map(|b| b.version.as_str()))
                    .await?,
            ),
            None => None,
        };
        let local = Local {
            base: base.map(|b| b.version.as_str()),
            base_hash: base.map(|b| b.content_hash.as_str()),
            disk_hash: disk,
            base_is_open_branch: base.is_some_and(|b| asked.heads.open_branches.contains(&b.version)),
            base_unsent: asked.base.is_some_and(|(_, unsent)| *unsent),
        };
        let remote = Remote {
            head: head.map(|h| h.id.as_str()),
            head_hash: head.map(|h| h.content_hash.as_str()),
        };
        // What kept an earlier load from working is settled, however the head got onto the disk
        // (played here and kept, for one): only a load would clear it, and none is due.
        if local.disk_hash.is_some() && local.disk_hash == remote.head_hash {
            self.set_problem(game, None);
        }
        let known = known.as_ref().and_then(|k| {
            Some(Known {
                version: k.version.as_deref()?,
                descends_from_base: k.descends_from_base,
                is_open_branch: k.is_open_branch,
            })
        });
        Ok(plan::plan(local, known, remote, save_mode))
    }

    /// The disk turned out to hold a version the server knows: remembers it, and says so if that
    /// replaced a newer one.
    pub(super) async fn record_known(
        &self,
        game: &str,
        planned: &Plan,
        disk: &disk::DiskState,
    ) -> anyhow::Result<()> {
        let (Some(version), Some(hash)) = (&planned.adopt, disk.content_hash.as_deref()) else {
            return Ok(());
        };
        // Before the base says that the disk holds that version: from then on nothing shows that it
        // replaced a newer one.
        if let Some(lost) = &planned.overwritten {
            self.report_overwritten(game, lost, version).await?;
        }
        self.adopt(game, version, hash, disk).await?;
        if planned.overwritten.is_some() {
            self.ui
                .info(
                    &say!(
                        "{game}: älterer Spielstand eingespielt",
                        "{game}: older save put back"
                    ),
                    pick(
                        "Ein anderes Programm hat einen neueren Stand ersetzt. Der neuere ist gesichert; in \
                         der Web-UI lässt er sich mit einem Klick zurückholen.",
                        "Another program replaced a newer state. The newer one is saved; one click in the web \
                         UI brings it back.",
                    ),
                )
                .await;
        }
        Ok(())
    }

    pub(super) async fn report_overwritten(&self, game: &str, lost: &str, found: &str) -> anyhow::Result<()> {
        let is_refused = |e: &anyhow::Error| e.downcast_ref::<Refused>().is_some_and(|r| r.status == 400);
        let reported = match self.client.overwritten(game, lost, found).await {
            // The server lost it, and the disk no longer holds it: the cache may, or it waits already.
            Err(e)
                if is_refused(&e)
                    && (self.send_if_lost(game, lost).await? || self.store.is_waiting(lost).await?) =>
            {
                self.send_of(game).await;
                // Reported once it is there: the base stays, so this is noticed again.
                anyhow::ensure!(
                    !self.store.is_waiting(lost).await?,
                    "the replaced version {lost} is not uploaded yet"
                );
                self.client.overwritten(game, lost, found).await
            }
            reported => reported,
        };
        match reported {
            // It will not take it next time either (it does not have that version).
            Err(e) if is_refused(&e) => {
                tracing::warn!("{game}: replaced by an older state, not reported: {e:#}");
                Ok(())
            }
            reported => reported,
        }
    }
}
