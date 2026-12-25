//! What this device tells the server about its games, and the list of save files Stellwerk
//! should leave alone: both are derived from the same scan.

use std::path::{Path, PathBuf};

use spielstand_protocol::{DeviceReport, GameReport, SaveMode};

use crate::{
    agent::Agent, client::Refused, disk, file_names::FileNames, foreign, settings,
    unclear::for_an_older_server,
};

/// How the saves of a game were found, for the web UI.
fn source(prefix: Option<&Path>, laufzeit: &[PathBuf], game_folders: &[PathBuf]) -> Option<String> {
    let prefix = prefix?;
    let text = prefix.to_string_lossy();
    let name = if laufzeit.iter().any(|p| p == prefix) {
        "laufzeit"
    } else if game_folders.iter().any(|f| prefix.starts_with(f)) {
        "gameFolder"
    } else if text.contains("/steamapps/compatdata/") {
        "steam"
    } else if text.contains("/Heroic/") || text.contains("heroic") {
        "heroic"
    } else if text.contains("lutris") {
        "lutris"
    } else {
        "wine"
    };
    Some(name.to_string())
}

/// The folder the saves are in: the deepest folder all of them share.
pub(crate) fn common_dir(files: &[PathBuf]) -> Option<PathBuf> {
    let mut dir = files.first()?.parent()?.to_path_buf();
    for f in files.iter().skip(1) {
        while !f.starts_with(&dir) {
            dir = dir.parent()?.to_path_buf();
        }
    }
    Some(dir)
}

impl Agent {
    /// The games this device keeps in step and the ones it has a problem with. Cheap: no scan
    /// of the whole manifest (that is `discover`'s job, which makes found games known).
    pub async fn games_here(&self) -> Vec<String> {
        let mut games = self.store.tracked_games().await.unwrap_or_default();
        games.extend(self.problems.lock().unwrap().keys().cloned());
        games.extend(self.held_back.lock().unwrap().keys().cloned());
        // A Switch game held by two emulators is backed up only once one is chosen: say so.
        let scanner = self.scanner.clone();
        let unclear = tokio::task::spawn_blocking(move || {
            scanner
                .emulator_games()
                .into_iter()
                .filter(|g| matches!(scanner.emulator_place(g), Some(Err(_))))
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        games.extend(unclear);
        games.sort();
        games.dedup();
        games
    }

    /// `names`: what its files are called (`Store::file_names`).
    pub fn game_report(&self, game: &str, names: &FileNames) -> GameReport {
        let disk::Found {
            sources,
            prefix,
            unclear,
        } = disk::find(self.scanner.as_ref(), game, names);
        let files: Vec<PathBuf> = sources.into_iter().map(|s| s.path).collect();
        let settings = self.settings();
        let laufzeit: Vec<PathBuf> = self
            .sources
            .laufzeit_games()
            .unwrap_or_default()
            .into_iter()
            .map(|g| g.prefix)
            .collect();
        let folders = settings::game_folders(&settings, &self.scanner.anchors().home);
        let (effective_mode, foreign_sync) = self.reported_mode(game);
        let emulator = self.scanner.emulator_place(game);
        let (emulator_name, emulator_problem) = match emulator {
            Some(Ok(place)) => (Some(place.emulator.to_string()), None),
            Some(Err(problem)) => (None, Some(problem)),
            None => (None, None),
        };
        GameReport {
            game: game.to_string(),
            location: common_dir(&files).map(|d| d.display().to_string()),
            source: emulator_name
                .or_else(|| source(prefix.as_deref(), &laufzeit, &folders))
                .or_else(|| {
                    let found_by = if settings::is_custom(&settings, game) {
                        "custom"
                    } else {
                        "ludusavi"
                    };
                    (!files.is_empty()).then(|| found_by.into())
                }),
            prefix: prefix.map(|p| p.display().to_string()),
            effective_mode,
            foreign_sync,
            problem: self.problem(game).or(emulator_problem).or(unclear),
            absent: false, // see `Agent::mark_absent`
            proposed: settings::is_proposed(&settings, game),
        }
    }

    /// Scans every game, tells the server and refreshes Stellwerk's exclusion list.
    pub async fn report(&self) -> anyhow::Result<DeviceReport> {
        let games = self.games_here().await;
        let agent = self.clone();
        let tracked = self.store.tracked_games().await?;
        let names = self.store.all_file_names().await?;
        let report = tokio::task::spawn_blocking(move || {
            let unnamed = FileNames::default();
            let names = |g: &str| names.get(g).unwrap_or(&unnamed);
            let mut games: Vec<GameReport> = games.iter().map(|g| agent.game_report(g, names(g))).collect();
            agent.mark_absent(&mut games, &tracked);
            DeviceReport {
                stellwerk_agent: agent.sources.stellwerk_installed(),
                laufzeit: agent.sources.laufzeit_games().is_some(),
                can_update: true,
                games,
            }
        })
        .await?;
        let problems = report
            .games
            .iter()
            .filter(|g| !g.absent)
            .filter_map(|g| Some((g.game.clone(), g.problem.clone()?)))
            .collect();
        self.status.update(|s| s.problems = problems);
        self.refresh_status().await;
        let (agent, games) = (
            self.clone(),
            report.games.iter().map(|g| g.game.clone()).collect::<Vec<_>>(),
        );
        tokio::task::spawn_blocking(move || agent.update_stellwerk(&games)).await?;
        if let Err(e) = self.client.report(&report).await {
            let not_understood = e.downcast_ref::<Refused>().is_some_and(|r| r.status == 422);
            anyhow::ensure!(not_understood, e);
            self.client.report(&for_an_older_server(report.clone())).await?;
        }
        Ok(report)
    }

    /// The save files of every game Spielstand moves itself, for Stellwerk to leave alone; also
    /// those of a game that is loaded only once it does.
    pub fn update_stellwerk(&self, games: &[String]) {
        let installed = self
            .sources
            .stellwerk_dir
            .as_deref()
            .filter(|d| foreign::stellwerk_installed(d));
        let Some(dir) = installed else {
            return;
        };
        let is_moved = |game: &str| self.configured_mode(game) == SaveMode::Sync;
        let files: Vec<PathBuf> = games
            .iter()
            .filter(|g| is_moved(g))
            .flat_map(|g| disk::find(self.scanner.as_ref(), g, &FileNames::default()).sources)
            .map(|s| disk::real_path(&s.path))
            .chain(self.awaited_places(is_moved))
            .collect();
        match foreign::write_drop_in(dir, &foreign::drop_in(&files)) {
            Ok(true) => tracing::info!("updated Stellwerk's exclusions"),
            Ok(false) => {}
            Err(e) => tracing::warn!("Stellwerk exclusions: {e:#}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_says_where_a_prefix_came_from() {
        let p = |s: &str| PathBuf::from(s);
        let laufzeit = vec![p("/g/Hades/prefix")];
        let folders = vec![p("/home/t/Games")];
        assert_eq!(
            source(Some(&p("/g/Hades/prefix")), &laufzeit, &folders).as_deref(),
            Some("laufzeit")
        );
        assert_eq!(
            source(Some(&p("/home/t/Games/ER/pfx")), &laufzeit, &folders).as_deref(),
            Some("gameFolder")
        );
        assert_eq!(
            source(Some(&p("/s/steamapps/compatdata/1/pfx")), &laufzeit, &folders).as_deref(),
            Some("steam")
        );
        assert_eq!(source(None, &laufzeit, &folders), None);
    }

    #[test]
    fn the_location_is_the_shared_folder() {
        let files = vec![PathBuf::from("/a/b/c/x.sav"), PathBuf::from("/a/b/d/y.sav")];
        assert_eq!(common_dir(&files), Some(PathBuf::from("/a/b")));
        assert_eq!(common_dir(&[]), None);
    }
}
