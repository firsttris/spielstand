//! Two PCs went on from the same state: asking the person, and doing what they chose.

use std::time::Duration;

use spielstand_protocol::{FileEntry, Trigger};

use crate::{
    agent::Agent, disk, file_names::FileNames, origin::Origins, restore::Cause, status, store::Base,
};

use super::{Choice, Mode, Outcome, Step};

impl Agent {
    /// Both sides changed: keeps this PC's state as a version, then asks if there is someone to.
    pub(super) async fn on_conflict(
        &self,
        game: &str,
        mode: Mode,
        head: &str,
        other: &str,
    ) -> anyhow::Result<Outcome> {
        self.snapshot(game, Trigger::CatchUp, None).await?;
        self.send_of(game).await;
        if self.is_unsent(game).await? {
            // The server cannot offer this PC's state as a choice yet.
            return Ok(Outcome::WaitsForUpload);
        }
        if mode == Mode::Background {
            self.announce_conflict(game).await;
            return Ok(Outcome::Conflict {
                head: head.to_string(),
            });
        }
        let choice = self
            .ui
            .ask_conflict(game, other, Duration::from_secs(self.config.question_seconds))
            .await;
        self.resolve(game, mode, choice, head).await
    }

    /// Nothing in it is worth a question: the head is loaded, and what was here stays a version.
    pub(super) async fn settle_minor(
        &self,
        game: &str,
        mode: Mode,
        head: String,
        here: &[FileEntry],
    ) -> anyhow::Result<Step> {
        let step = self
            .load_head(game, mode, head.clone(), Cause::Minor(here))
            .await?;
        if matches!(step, Step::Done(Outcome::GameRuns)) {
            // Kept right away all the same: the game may change it.
            self.upload_change(game, Some(&head)).await?;
        }
        Ok(step)
    }

    /// The disk holds `version` already: remember it and where it lies, tell the server.
    pub(super) async fn adopt(
        &self,
        game: &str,
        version: &str,
        hash: &str,
        disk: &disk::DiskState,
    ) -> anyhow::Result<()> {
        let is_new_here = self.store.base(game).await?.is_none();
        self.store
            .hold(
                game,
                &Base {
                    version: version.to_string(),
                    content_hash: hash.to_string(),
                },
                &FileNames::new(disk.files.iter().map(|f| f.path.clone())),
            )
            .await?;
        let origins = Origins::of(self.scanner.as_ref(), game, &disk.sources, disk.prefix.as_deref());
        self.store.set_origins(game, version, &origins).await?;
        if is_new_here {
            self.places_changed.notify_one();
        }
        self.client.report_base(game, version).await
    }

    /// Answers this PC's open conflict about `game` from outside a launch (the command line, a
    /// tray): `Mine` keeps this PC's state as the head, `Theirs` loads the head, backing up the disk
    /// first. `None` when this PC has no open conflict about it.
    pub async fn answer_conflict(&self, game: &str, choice: Choice) -> anyhow::Result<Option<Outcome>> {
        self.answer_shown_conflict(game, choice, None).await
    }

    /// [`Agent::answer_conflict`] for a person who was shown the head `seen` before: another one has
    /// taken its place if a PC uploaded meanwhile, and nothing is done about a state nobody looked at.
    pub async fn answer_shown_conflict(
        &self,
        game: &str,
        choice: Choice,
        seen: Option<&str>,
    ) -> anyhow::Result<Option<Outcome>> {
        let game = &self.scanner.goes_by(game);
        let _working = self.lock_game(game, Mode::Manual).await?;
        let heads = self.client.heads().await?;
        let base = self.store.base(game).await?;
        let (Some(base), Some(head)) = (base, heads.heads.get(game)) else {
            return Ok(None);
        };
        if !heads.open_branches.contains(&base.version) {
            return Ok(None);
        }
        if seen.is_some_and(|seen| seen != head.id) {
            return Ok(Some(Outcome::Conflict {
                head: head.id.clone(),
            }));
        }
        let outcome = self.resolve(game, Mode::Manual, choice, &head.id).await?;
        // Like a flow: the tray follows (it is open still only if the head moved meanwhile).
        self.note_conflict(game, status::conflict_after(&outcome, true, false));
        Ok(Some(outcome))
    }

    /// Acts on the answer to a conflict question; no answer keeps the local state.
    pub(super) async fn resolve(
        &self,
        game: &str,
        mode: Mode,
        choice: Choice,
        head: &str,
    ) -> anyhow::Result<Outcome> {
        match choice {
            Choice::Theirs => {
                self.load(game, head, mode, Cause::Chosen).await?;
                Ok(Outcome::Loaded(head.to_string()))
            }
            Choice::Mine => {
                let base = self
                    .store
                    .base(game)
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("no local state"))?;
                let outcome = self.client.promote(&base.version, Some(head)).await?;
                if outcome.promoted {
                    Ok(Outcome::Uploaded)
                } else {
                    Ok(Outcome::Conflict {
                        head: outcome.head.unwrap_or_default(),
                    })
                }
            }
            Choice::NoAnswer => Ok(Outcome::Conflict {
                head: head.to_string(),
            }),
        }
    }
}
