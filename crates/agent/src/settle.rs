//! After a crash: what becomes of a load that did not end (see `journal`). Judged by the files'
//! contents alone, never by times. A load that got through is noted as such; one that stopped
//! halfway is undone, after which the usual flow decides anew; and where the person played on, their
//! state stays, to become a version of its own like any other.

use spielstand_protocol::GameProblem;

use crate::{
    agent::Agent,
    disk,
    file_names::FileNames,
    gate,
    journal::{self, Load},
    lang::pick,
    say,
    store::Base,
    swap::{self, Standing},
    sync::Mode,
    unclear::{self, Unclear},
};

impl Agent {
    /// Settles the load of `game` that did not end, if there is one, for a flow that holds the
    /// game's lock. An error: the disk may hold a mixture, so no flow goes on with it.
    pub(crate) async fn settle(&self, game: &str, mode: Mode) -> anyhow::Result<()> {
        let load = match journal::read(&self.dirs, game) {
            // From another version of the agent: it says nothing this one could go by.
            Err(e) if e.is::<serde_json::Error>() => {
                tracing::warn!("{game}: the record of a load makes no sense, put aside: {e:#}");
                return journal::put_aside(&self.dirs, game);
            }
            read => read,
        };
        let settled = match load {
            Ok(Some(load)) => self.settle_load(game, mode, load).await,
            Ok(None) => return Ok(()),
            // There is one, and the disk may hold a mixture.
            Err(e) => Err(e.context("the record of a load that did not end cannot be read")),
        };
        if let Err(e) = &settled
            && gate::refusal(e).is_none()
        {
            let failed = || GameProblem::Failed {
                message: format!("{e:#}"),
            };
            self.set_problem(game, Some(unclear::problem_of(e).unwrap_or_else(failed)));
        }
        settled
    }

    async fn settle_load(&self, game: &str, mode: Mode, load: Load) -> anyhow::Result<()> {
        let base = self.store.base(game).await?;
        if !load.fits(base.as_ref()) {
            swap::remove_staged(&load);
            return journal::remove(&self.dirs, game);
        }
        let version = Base {
            version: load.version.id.clone(),
            content_hash: load.version.content_hash.clone(),
        };
        // Usually it is here; the disk may have to go back to it. Not sent yet: in the outbox.
        if let Some(previous) = &load.previous
            && self.package_of(&previous.id) == self.cached(&previous.id)
            && let Err(e) = self.blob_for(previous).await
        {
            tracing::warn!("{game}: package of {}: {e:#}", previous.id);
        }
        let names = FileNames::of(&load.version);
        let writing = self.writes.clone().read_owned().await;
        let (agent, g) = (self.clone(), game.to_string());
        let put_right = move || agent.put_right(&g, mode, &load).map(|s| (s, writing));
        let (standing, _writing) = tokio::task::spawn_blocking(put_right).await??;
        tracing::warn!("{game}: a load of {} did not end: {standing:?}", version.version);
        match standing {
            Standing::Away => return Ok(()),
            Standing::Whole if base.as_ref() != Some(&version) => {
                self.store.hold(game, &version, &names).await?;
                self.places_changed.notify_one();
                if let Err(e) = self.client.report_base(game, &version.version).await {
                    tracing::warn!("report base: {e:#}");
                }
            }
            Standing::PlayedOn => {
                self.ui
                    .info(
                        &say!(
                            "{game}: Laden wurde unterbrochen",
                            "{game}: loading was interrupted"
                        ),
                        pick(
                            "Danach hat sich der Spielstand auf diesem PC geändert; er bleibt, wie er ist. Der \
                             Stand von davor und der geladene sind gesichert; in der Web-UI lässt sich jeder \
                             davon laden.",
                            "The save on this PC changed after that; it stays as it is. The state from before \
                             and the loaded one are saved; either can be loaded in the web UI.",
                        ),
                    )
                    .await;
            }
            Standing::Whole | Standing::Untouched | Standing::Part => {}
        }
        journal::remove(&self.dirs, game)?;
        self.set_problem(game, None);
        Ok(())
    }

    /// The disk part of it.
    fn put_right(&self, game: &str, mode: Mode, load: &Load) -> anyhow::Result<Standing> {
        let judged = || swap::judge(load, &disk::every_save_file(self.scanner.as_ref(), game)?);
        let mut standing = judged()?;
        let _turn = match standing {
            Standing::Part => Some(self.turn_to_write(game, mode)?),
            _ => None,
        };
        if standing == Standing::Part {
            // Again, now that nobody starts the game: it may have been played a moment ago.
            standing = judged()?;
        }
        match standing {
            Standing::Part => swap::roll_back(load, &|version| self.package_of(&version.id))?,
            Standing::Away => {
                let files = disk::every_save_file(self.scanner.as_ref(), game)?;
                if let Some(folder) = swap::half_away(load, &files)? {
                    let place = folder.display().to_string();
                    return Err(Unclear(GameProblem::PlaceMissing { place }).into());
                }
            }
            Standing::Untouched | Standing::Whole | Standing::PlayedOn => swap::remove_staged(load),
        }
        Ok(standing)
    }

    /// Settles every game a crash left something of, when the service starts.
    pub(crate) async fn settle_all(&self) {
        for game in journal::games(&self.dirs) {
            if let Err(e) = self.lock_game(&game, Mode::Background).await {
                tracing::warn!("{game}: settling an interrupted load: {e:#}");
            }
        }
    }
}
