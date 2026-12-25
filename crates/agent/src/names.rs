//! A game's name is its key, here and on the server, and the manifest is not the last word on it: a
//! game it renamed goes by the name it has versions under (see `engine/names.rs`), and one it no
//! longer has the places of is said, not left out.

use std::{collections::BTreeSet, path::PathBuf};

use spielstand_protocol::{GameProblem, HeadsResponse};

use crate::{agent::Agent, config::Dirs, engine::UsedNames, say, unclear::Unclear};

/// The server's games as last seen, so that every process knows the same names from its start, also
/// without the server.
fn file(dirs: &Dirs) -> PathBuf {
    dirs.data.join("server-games.json")
}

fn load(dirs: &Dirs) -> BTreeSet<String> {
    let text = std::fs::read(file(dirs)).ok();
    text.and_then(|t| serde_json::from_slice(&t).ok())
        .unwrap_or_default()
}

fn save(dirs: &Dirs, games: &BTreeSet<String>) -> std::io::Result<()> {
    let new = file(dirs).with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&new, serde_json::to_vec(games)?)?;
    std::fs::rename(new, file(dirs))
}

impl Agent {
    /// The server's heads; with them, the names its games go by.
    pub(crate) async fn heads(&self) -> anyhow::Result<HeadsResponse> {
        let heads = self.client.heads().await?;
        self.learn_names(Some(&heads)).await;
        Ok(heads)
    }

    /// Tells the scanner the names in use: this PC's games, the server's and the settings'.
    pub async fn learn_names(&self, heads: Option<&HeadsResponse>) {
        let tracked = self.store.tracked_games().await.unwrap_or_default();
        let seen: Option<BTreeSet<String>> = heads.map(|h| h.heads.keys().cloned().collect());
        let agent = self.clone();
        let learn = move || {
            let known = load(&agent.dirs);
            if let Some(seen) = seen.as_ref().filter(|seen| **seen != known)
                && let Err(e) = save(&agent.dirs, seen)
            {
                tracing::warn!("keeping the names of the server's games: {e}");
            }
            let settings = agent.settings_as_sent();
            let used = UsedNames {
                with_versions: tracked.into_iter().chain(seen.unwrap_or(known)).collect(),
                in_settings: settings
                    .game_modes
                    .into_keys()
                    .chain(settings.prefix_choices.into_keys())
                    .chain(settings.custom_games.into_iter().map(|g| g.name))
                    .collect(),
            };
            if agent.scanner.use_names(used) {
                tracing::info!("a game the manifest renamed goes by the name it has versions under");
                agent.configure_scanner();
                *agent.installs.lock().unwrap() = None;
            }
        };
        if let Err(e) = tokio::task::spawn_blocking(learn).await {
            tracing::warn!("learning the games' names: {e}");
        }
    }

    /// Both are names of one game.
    pub(crate) fn is_same_game(&self, a: &str, b: &str) -> bool {
        a == b || self.scanner.goes_by(a) == self.scanner.goes_by(b)
    }

    /// An error if the manifest had the places of the saves of `game` when they were backed up, and no
    /// longer has them: nothing would be found, and nobody would know that it is backed up no more. A
    /// custom game that was removed is not meant.
    pub(crate) async fn check_still_listed(&self, game: &str) -> anyhow::Result<()> {
        let (scanner, name) = (self.scanner.clone(), game.to_string());
        let look = move || {
            let is_listed = scanner.lists_saves(&name);
            let is_found = || scanner.save_files(&name).map_or(true, |files| !files.is_empty());
            (
                is_listed,
                is_listed && scanner.in_manifest(&name),
                is_listed || is_found(),
            )
        };
        let (is_listed, is_in_manifest, is_found) = tokio::task::spawn_blocking(look).await?;
        if is_in_manifest {
            return self.store.note_in_manifest(game).await;
        }
        if is_listed || is_found || !self.store.was_in_manifest(game).await? {
            return Ok(());
        }
        let message = say!(
            "Ludusavis Liste der Spiele nennt für dieses Spiel keine Orte mehr. Bis du sie als eigenes Spiel \
             mit demselben Namen einträgst (Einstellungen → Eigene Spiele), wird es nicht gesichert",
            "Ludusavi's list of games no longer names any places for this game. Until you add them as a \
             custom game of the same name (Settings → Custom games), it is not backed up"
        );
        let gone = Unclear(GameProblem::BackupFailed { message }).into();
        self.backup_failed(game, &gone);
        Err(gone)
    }
}
