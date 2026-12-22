//! Before a version is loaded, the places it goes to are checked like the saves that are there:
//! on a new PC there are none yet, and the first load would put them into a folder another
//! program keeps in step. Such a game is held back, shown like any other that is only backed up
//! for that reason, and its places are on Stellwerk's list, so it leaves them out and the next
//! try goes through.

use std::path::PathBuf;

use spielstand_protocol::ForeignSync;

use crate::{agent::Agent, disk, foreign};

/// Where a game's saves would go, with the program that syncs that folder.
#[derive(Clone, Debug)]
pub(crate) struct HeldBack {
    pub foreign: ForeignSync,
    pub targets: Vec<PathBuf>,
}

impl Agent {
    /// Whether another program would sync the files of `version` of `game` where they go here.
    /// Where that is unclear the load itself says so.
    pub(crate) async fn is_held_back(&self, game: &str, version: &str) -> anyhow::Result<bool> {
        let meta = self.client.meta(version).await?;
        let agent = self.clone();
        let found = tokio::task::spawn_blocking(move || {
            let prefix = agent.prefix_for(&meta.game, &meta).ok()?;
            let places = disk::targets(&meta, &agent.scanner.anchors(), prefix.as_deref()).ok()?;
            let targets: Vec<PathBuf> = places.into_iter().map(|(_, target)| target).collect();
            let foreign = foreign::check(&targets, agent.sources.stellwerk_installed())?;
            Some(HeldBack { foreign, targets })
        })
        .await?;
        let Some(found) = found else {
            self.no_longer_held_back(game);
            return Ok(false);
        };
        let held = !found.foreign.excluded;
        if held {
            tracing::info!("{game}: not loaded, {} syncs its folder", found.foreign.tool);
        }
        self.held_back.lock().unwrap().insert(game.to_string(), found);
        Ok(held)
    }

    pub(crate) fn no_longer_held_back(&self, game: &str) {
        self.held_back.lock().unwrap().remove(game);
    }

    /// The program that keeps `game` from being loaded for the first time.
    pub(crate) fn holding_back(&self, game: &str) -> Option<ForeignSync> {
        let held = self.held_back.lock().unwrap();
        held.get(game).map(|h| h.foreign.clone())
    }

    /// Where the saves of the games held back would go.
    pub(crate) fn awaited_places(&self, is_wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
        let held = self.held_back.lock().unwrap();
        held.iter()
            .filter(|(game, _)| is_wanted(game))
            .flat_map(|(_, h)| h.targets.iter().map(|t| disk::real_path(t)))
            .collect()
    }
}
