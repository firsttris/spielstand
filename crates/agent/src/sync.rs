//! The flows: what happens before a game starts, after it ends, when a save file changes and
//! when the server pushes a new head. Every write goes through `Agent::load` (see `gate`), which
//! snapshots first; in backup mode nothing but an explicit restore ever writes.

use std::time::Duration;

use async_trait::async_trait;
use spielstand_core::{
    decide::{Decision, Local, Remote},
    plan::{self, Known, Plan, SyncMode},
};
use spielstand_protocol::{HeadsResponse, Trigger, UploadStatus};

use crate::{
    agent::{Agent, sync_mode},
    client::Refused,
    disk,
    gate::{self, Refusal},
    lang::pick,
    origin::{self, Here, Origins},
    outbox::LAUNCH_TRANSFER,
    pass::Pass,
    restore::Cause,
    say, status,
    store::Base,
    text,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Mine,
    Theirs,
    NoAnswer,
}

/// How the agent talks to the person at the PC (desktop notifications in the real agent).
#[async_trait]
pub trait Ui: Send + Sync {
    async fn ask_conflict(&self, game: &str, other_device: &str, timeout: Duration) -> Choice;
    async fn warn_playing_elsewhere(&self, game: &str, device: &str);
    async fn info(&self, title: &str, body: &str);
}

/// A `Ui` that never answers; questions fall back to keeping the local state.
pub struct Silent;

#[async_trait]
impl Ui for Silent {
    async fn ask_conflict(&self, _: &str, _: &str, _: Duration) -> Choice {
        Choice::NoAnswer
    }
    async fn warn_playing_elsewhere(&self, _: &str, _: &str) {}
    async fn info(&self, _: &str, _: &str) {}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// This process is about to start the game: questions may be asked.
    Launch,
    /// Asked for on the command line or in the web UI: questions may be asked, the game may run.
    Manual,
    /// In the background: nothing is asked, conflicts wait for the web UI.
    Background,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    UpToDate,
    Uploaded,
    Loaded(String),
    Conflict {
        head: String,
    },
    SkippedSteamCloud,
    Offline,
    /// The disk holds a state that still waits for its upload; until then nothing is loaded.
    WaitsForUpload,
    /// There is a newer state, but the game runs; nothing was loaded.
    GameRuns,
}

/// What the server said, and what this PC knew before it was asked.
#[derive(Clone, Copy)]
struct Asked<'a> {
    heads: &'a HeadsResponse,
    /// The heads were fetched for this decision, not earlier in a pass.
    fresh: bool,
    /// The game's base, and whether it waits for its upload.
    base: Option<&'a (Base, bool)>,
    /// The flow decides again, so the listing a pass shares was not enough.
    again: bool,
}

/// What a flow does after it decided.
enum Step {
    Done(Outcome),
    /// What the decision rests on is no longer so: look at everything again.
    Again,
}

/// How often a flow decides again before it leaves the game for later.
const DECISIONS: usize = 4;

/// Whose the head is, as a person reads it: the PC's name (its id from a server without names).
pub fn head_device(head: &spielstand_protocol::HeadSummary) -> String {
    head.device_name.clone().unwrap_or_else(|| head.device.clone())
}

impl Agent {
    /// Brings one game in line with the server, in the mode in effect for it.
    pub async fn sync_game(&self, game: &str, mode: Mode) -> anyhow::Result<Outcome> {
        self.sync_in(game, mode, None).await
    }

    /// [`Agent::sync_game`] as part of a pass over many games.
    pub async fn sync_in(&self, game: &str, mode: Mode, pass: Option<&Pass>) -> anyhow::Result<Outcome> {
        self.run(game, mode, None, pass).await
    }

    /// A save file changed: record it, never write (the game may be running right now).
    pub async fn observe(&self, game: &str) -> anyhow::Result<Outcome> {
        self.observe_in(game, None).await
    }

    /// [`Agent::observe`] as part of a pass over many games.
    pub async fn observe_in(&self, game: &str, pass: Option<&Pass>) -> anyhow::Result<Outcome> {
        self.run(game, Mode::Background, Some(SyncMode::Backup), pass)
            .await
    }

    /// `save_mode` is the mode in effect when not given, judged by the saves found.
    async fn run(
        &self,
        game: &str,
        mode: Mode,
        save_mode: Option<SyncMode>,
        pass: Option<&Pass>,
    ) -> anyhow::Result<Outcome> {
        let outcome = self.run_once(game, mode, save_mode, pass).await;
        if let (Err(_) | Ok(Outcome::Offline | Outcome::WaitsForUpload), Some(pass)) = (&outcome, pass) {
            pass.forget_heads().await;
        }
        if outcome.is_ok() {
            self.backup_works(game);
        }
        outcome
    }

    async fn run_once(
        &self,
        game: &str,
        mode: Mode,
        save_mode: Option<SyncMode>,
        pass: Option<&Pass>,
    ) -> anyhow::Result<Outcome> {
        let _working = match self.lock_game(game, mode).await {
            Err(e) if gate::refusal(&e) == Some(Refusal::GameRuns) => return Ok(Outcome::GameRuns),
            working => working?,
        };
        for n in 0..DECISIONS {
            self.send_of(game).await;
            // Before the heads: a version confirmed after this read may be missing in them.
            let base = self.store.base_and_unsent(game).await?;
            let Ok((heads, fresh)) = self.heads_in(pass).await else {
                // Without the server nothing is decided, but a changed disk is kept right away:
                // the game may overwrite it the moment it starts.
                self.snapshot(game, Trigger::CatchUp, None).await?;
                return Ok(Outcome::Offline);
            };
            let was_open = base
                .as_ref()
                .is_some_and(|(b, _)| heads.open_branches.contains(&b.version));
            let state = Asked {
                heads: &heads,
                fresh,
                base: base.as_ref(),
                again: n > 0,
            };
            match self.decide_and_act(game, mode, save_mode, state).await? {
                Step::Done(outcome) => {
                    let version = |b: Option<Base>| b.map(|b| b.version);
                    let moved = version(self.store.base(game).await?) != version(base.map(|(b, _)| b));
                    self.note_conflict(game, status::conflict_after(&outcome, was_open, moved));
                    return Ok(outcome);
                }
                Step::Again => {
                    if let Some(pass) = pass {
                        pass.forget_heads().await;
                    }
                }
            }
        }
        Err(Refusal::Changed.into())
    }

    /// [`Agent::run`] once the server answered: decides and carries the decision out.
    async fn decide_and_act(
        &self,
        game: &str,
        mode: Mode,
        save_mode: Option<SyncMode>,
        asked: Asked<'_>,
    ) -> anyhow::Result<Step> {
        // One lookup, off the runtime's threads, for both the mode and the state.
        let again = asked.again;
        let looked = {
            let scanner = self.scanner.clone();
            let (g, hashes) = (game.to_string(), self.hashes.clone());
            tokio::task::spawn_blocking(move || {
                let files = match again {
                    true => scanner.save_files(&g),
                    false => scanner.save_files_for_deciding(&g),
                }?;
                disk::read_changed(scanner.as_ref(), &g, files.clone(), &hashes).map(|d| (d, files))
            })
            .await?
        };
        if let Err(e) = &looked {
            self.backup_failed(game, e);
        }
        let (disk, files) = looked?;
        if let Some((base, _)) = asked.base
            && !self.follows(game, base, &disk).await?
        {
            return Ok(Step::Again);
        }
        let save_mode = save_mode.unwrap_or_else(|| sync_mode(self.mode_with(game, &files).0));
        let head = asked.heads.heads.get(game);
        let planned = match self
            .plan(game, asked, disk.content_hash.as_deref(), save_mode)
            .await
        {
            Ok(planned) => planned,
            Err(e) => {
                // Whether the disk holds a state of its own or an older one again is not known:
                // kept like without the server, and nothing decided by it.
                tracing::warn!("{game}: whether the server knows this state: {e:#}");
                self.snapshot(game, Trigger::CatchUp, None).await?;
                return Ok(Step::Done(Outcome::Offline));
            }
        };
        let cloud = self.scanner.steam_cloud(game) && !self.config.restore_steam_cloud_games;
        // Heads a pass fetched a while ago may be older than what another process of this PC
        // uploaded since (the launch wrapper): never load, or ask a question, by those.
        let rests_on_the_head = match planned.decision {
            Decision::FastForward { .. } => !cloud,
            Decision::Conflict { .. } => true,
            _ => false,
        };
        if rests_on_the_head && !asked.fresh {
            return Ok(Step::Again);
        }
        if let Some((base, false)) = asked.base {
            let here = (base, disk.content_hash.as_deref());
            match self.settle_lost(game, here, head, &planned.decision).await {
                Ok(true) => return Ok(Step::Again),
                Ok(false) => {}
                Err(e) => {
                    tracing::warn!("{game}: whether the server knows the state here: {e:#}");
                    return Ok(Step::Done(Outcome::Offline));
                }
            }
        }
        self.record_known(game, &planned, &disk).await?;
        match planned.decision {
            Decision::Nothing => Ok(Step::Done(Outcome::UpToDate)),
            Decision::WaitForUpload => Ok(Step::Done(Outcome::WaitsForUpload)),
            Decision::Adopt { version } => {
                let hash = head.map(|h| h.content_hash.clone()).unwrap_or_default();
                self.adopt(game, &version, &hash, &disk).await?;
                Ok(Step::Done(Outcome::UpToDate))
            }
            Decision::Upload => {
                let head = head.map(|h| h.id.clone()).unwrap_or_default();
                self.upload_change(game, head).await.map(Step::Done)
            }
            Decision::FastForward { .. } if cloud => Ok(Step::Done(Outcome::SkippedSteamCloud)),
            Decision::FastForward { version } => self.fast_forward(game, mode, version).await,
            Decision::Conflict { head: id } => {
                let other = head.map(head_device).unwrap_or_default();
                self.on_conflict(game, mode, &id, &other).await.map(Step::Done)
            }
        }
    }

    /// Whether what is on the disk follows on `base`; if not, the game has no base any more.
    async fn follows(&self, game: &str, base: &Base, disk: &disk::DiskState) -> anyhow::Result<bool> {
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
    async fn plan(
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
    async fn record_known(&self, game: &str, planned: &Plan, disk: &disk::DiskState) -> anyhow::Result<()> {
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

    async fn report_overwritten(&self, game: &str, lost: &str, found: &str) -> anyhow::Result<()> {
        match self.client.overwritten(game, lost, found).await {
            // It will not take it next time either (it no longer has that version).
            Err(e) if e.downcast_ref::<Refused>().is_some_and(|r| r.status == 400) => {
                tracing::warn!("{game}: replaced by an older state, not reported: {e:#}");
                Ok(())
            }
            reported => reported,
        }
    }

    async fn upload_change(&self, game: &str, head: String) -> anyhow::Result<Outcome> {
        self.snapshot(game, Trigger::CatchUp, None).await?;
        let sent = self.send_of(game).await;
        if let Some(e) = &sent.failed {
            tracing::warn!("{game}: waits for its upload: {e:#}");
            return Ok(Outcome::WaitsForUpload);
        }
        Ok(match sent.status_of(game) {
            Some(UploadStatus::Branch) => Outcome::Conflict { head },
            _ => Outcome::Uploaded,
        })
    }

    async fn is_unsent(&self, game: &str) -> anyhow::Result<bool> {
        Ok(self
            .store
            .base_and_unsent(game)
            .await?
            .is_some_and(|(_, unsent)| unsent))
    }

    async fn fast_forward(&self, game: &str, mode: Mode, version: String) -> anyhow::Result<Step> {
        if self.is_held_back(game, &version).await? {
            // As if it were only backed up here: nothing to do.
            return Ok(Step::Done(Outcome::UpToDate));
        }
        let loaded = self.load(game, &version, mode, Cause::FastForward).await;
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

    /// Both sides changed: keeps this PC's state as a version, then asks if there is someone to.
    async fn on_conflict(&self, game: &str, mode: Mode, head: &str, other: &str) -> anyhow::Result<Outcome> {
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

    /// The disk holds `version` already: remember it and where it lies, tell the server.
    async fn adopt(
        &self,
        game: &str,
        version: &str,
        hash: &str,
        disk: &disk::DiskState,
    ) -> anyhow::Result<()> {
        let is_new_here = self.store.base(game).await?.is_none();
        self.store
            .set_base(
                game,
                &Base {
                    version: version.to_string(),
                    content_hash: hash.to_string(),
                },
            )
            .await?;
        let origins = Origins::of(game, &disk.sources, disk.prefix.as_deref());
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
        let _working = self.lock_game(game, Mode::Manual).await?;
        let heads = self.client.heads().await?;
        let base = self.store.base(game).await?;
        let (Some(base), Some(head)) = (base, heads.heads.get(game)) else {
            return Ok(None);
        };
        if !heads.open_branches.contains(&base.version) {
            return Ok(None);
        }
        let outcome = self.resolve(game, Mode::Manual, choice, &head.id).await?;
        // Like a flow: the tray follows (it is open still only if the head moved meanwhile).
        self.note_conflict(game, status::conflict_after(&outcome, true, false));
        Ok(Some(outcome))
    }

    /// Acts on the answer to a conflict question; no answer keeps the local state.
    async fn resolve(&self, game: &str, mode: Mode, choice: Choice, head: &str) -> anyhow::Result<Outcome> {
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

    /// Before a game starts. Never stops the start: at worst the local state is played.
    pub async fn prepare_launch(&self, game: &str) -> Outcome {
        if let Ok(heads) = self.client.heads().await
            && let Some(device) = heads.playing_elsewhere.get(game)
        {
            self.ui.warn_playing_elsewhere(game, device).await;
        }
        let _ = self.client.presence(Some(game)).await;
        let launching = Self {
            transfer_limit: Some(LAUNCH_TRANSFER),
            ..self.clone()
        };
        let synced = launching.sync_game(game, Mode::Launch).await;
        if let Err(e) = &synced {
            tracing::error!("{game}: before start: {e:#}");
        }
        if let Some((title, body)) = text::not_synced(game, &synced) {
            self.ui.info(&title, &body).await;
        }
        synced.unwrap_or(Outcome::Offline)
    }

    /// After a game ended: snapshot, upload, tell the server the game stopped.
    pub async fn after_session(&self, game: &str, seconds: u64) -> anyhow::Result<Outcome> {
        let working = self.lock_game(game, Mode::Manual).await;
        if working.is_err() {
            let _ = self.client.presence(None).await;
        }
        let _working = working?;
        let made = self.snapshot(game, Trigger::Session, Some(seconds)).await?;
        let _ = self.client.presence(None).await;
        let mut sent = self.send_of(game).await;
        // The server refused this game's package: pack the files again, under the lock held here
        if self.needs_repack(game).await?
            && self
                .snapshot(game, Trigger::Session, Some(seconds))
                .await?
                .is_some()
        {
            sent = self.send_of(game).await;
        }
        if sent.failed.is_some() {
            return Ok(Outcome::Offline);
        }
        Ok(match sent.status_of(game) {
            None if made.is_none() => Outcome::UpToDate,
            Some(UploadStatus::Branch) => {
                self.note_conflict(game, Some(true));
                self.announce_conflict(game).await;
                Outcome::Conflict { head: String::new() }
            }
            _ => Outcome::Uploaded,
        })
    }
}
