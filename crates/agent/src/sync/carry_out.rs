//! Doing what was decided about a game.

use spielstand_core::decide::Decision;
use spielstand_protocol::{HeadSummary, Trigger, UploadStatus};

use crate::{
    agent::Agent,
    disk::DiskState,
    gate::{self, Refusal},
    restore::Cause,
};

use super::{Mode, Outcome, Step, head_device};

/// What the decision was made from.
pub(super) struct Found<'a> {
    pub head: Option<&'a HeadSummary>,
    pub disk: &'a DiskState,
    /// The disk has changed since its base, but only in side files (see `minor`).
    pub only_side_files: bool,
    /// Steam syncs the game: nothing is loaded without being asked for.
    pub cloud: bool,
}

impl Agent {
    pub(super) async fn carry_out(
        &self,
        game: &str,
        mode: Mode,
        decision: Decision,
        found: Found<'_>,
    ) -> anyhow::Result<Step> {
        let Found {
            head,
            disk,
            only_side_files,
            cloud,
        } = found;
        match decision {
            Decision::Nothing => Ok(Step::Done(Outcome::UpToDate)),
            Decision::WaitForUpload => Ok(Step::Done(Outcome::WaitsForUpload)),
            Decision::Adopt { version } => {
                let hash = head.map(|h| h.content_hash.clone()).unwrap_or_default();
                self.adopt(game, &version, &hash, disk).await?;
                Ok(Step::Done(Outcome::UpToDate))
            }
            Decision::Upload => {
                let head = head.map(|h| h.id.as_str());
                self.upload_change(game, head).await.map(Step::Done)
            }
            Decision::FastForward { .. } if cloud => Ok(Step::Done(Outcome::SkippedSteamCloud)),
            Decision::FastForward { version } => {
                let cause = match only_side_files {
                    true => Cause::Minor(&disk.files),
                    false => Cause::FastForward,
                };
                self.fast_forward(game, mode, version, cause).await
            }
            Decision::Conflict { head: id } => {
                let may_load = !cloud && self.is_same_progress(game, &disk.files, &id).await;
                if may_load && !self.is_held_back(game, &id).await? {
                    return self.settle_minor(game, mode, id, &disk.files).await;
                }
                let other = head.map(head_device).unwrap_or_default();
                self.on_conflict(game, mode, &id, &other).await.map(Step::Done)
            }
        }
    }

    pub(super) async fn upload_change(&self, game: &str, head: Option<&str>) -> anyhow::Result<Outcome> {
        let parent = self.store.base(game).await?.map(|b| b.version);
        let made = self.snapshot(game, Trigger::CatchUp, None).await?;
        // The head moved on: this would be a second state to choose from.
        if let (Some(made), Some(head)) = (&made, head.filter(|h| parent.as_deref() != Some(h)))
            && self.is_same_progress(game, &made.files, head).await
        {
            self.store.set_aside_version(&made.id).await?;
        }
        let sent = self.send_of(game).await;
        if let Some(e) = &sent.failed {
            tracing::warn!("{game}: waits for its upload: {e:#}");
            return Ok(Outcome::WaitsForUpload);
        }
        Ok(match sent.status_of(game) {
            Some(UploadStatus::Branch) => Outcome::Conflict {
                head: head.unwrap_or_default().to_string(),
            },
            _ => Outcome::Uploaded,
        })
    }

    async fn fast_forward(
        &self,
        game: &str,
        mode: Mode,
        version: String,
        cause: Cause<'_>,
    ) -> anyhow::Result<Step> {
        if self.is_held_back(game, &version).await? {
            // As if it were only backed up here: nothing to do.
            return Ok(Step::Done(Outcome::UpToDate));
        }
        self.load_head(game, mode, version, cause).await
    }

    pub(super) async fn load_head(
        &self,
        game: &str,
        mode: Mode,
        version: String,
        cause: Cause<'_>,
    ) -> anyhow::Result<Step> {
        let loaded = self.load(game, &version, mode, cause).await;
        if loaded.is_ok() {
            self.no_longer_held_back(game);
        }
        match loaded {
            Ok(()) => Ok(Step::Done(Outcome::Loaded(version))),
            Err(e) => match gate::refusal(&e) {
                Some(Refusal::GameRuns) => Ok(Step::Done(Outcome::GameRuns)),
                Some(Refusal::Changed) => Ok(Step::Again),
                _ => Err(e),
            },
        }
    }
}
