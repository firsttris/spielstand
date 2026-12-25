//! A game the service saw start without the launch option: nothing may be loaded into it any
//! more, but the person learns what they are about to play on top of, while quitting without
//! saving still loses nothing. The running game itself is never touched.

use spielstand_protocol::{HeadsResponse, SaveMode};

use crate::{agent::Agent, say, sync::head_device};

/// What to tell the person when `game` starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Another PC is playing it right now.
    PlayingElsewhere { device: String },
    /// This PC's state and another PC's are both open; playing on builds on this PC's.
    OpenConflict { device: String },
    /// The server has a newer state (from `device`) that was not loaded here.
    NotLoaded { device: String },
}

/// What this PC knows when `game` starts.
pub struct Start<'a> {
    pub heads: &'a HeadsResponse,
    /// The version this PC's disk held at its last sync.
    pub base: Option<&'a str>,
    /// The mode in effect here; in *back up only* nothing is ever loaded, so nothing is behind.
    pub mode: SaveMode,
    /// A Steam Cloud game that is not loaded automatically.
    pub steam_cloud_skipped: bool,
    /// `base` is this PC's own state still waiting in the outbox: the PC is ahead, not behind.
    pub base_unsent: bool,
}

pub fn notice(game: &str, start: &Start<'_>) -> Option<Notice> {
    if let Some(device) = start.heads.playing_elsewhere.get(game) {
        return Some(Notice::PlayingElsewhere {
            device: device.clone(),
        });
    }
    let head = start.heads.heads.get(game)?;
    let device = head_device(head);
    if start
        .base
        .is_some_and(|b| start.heads.open_branches.iter().any(|o| o == b))
    {
        return Some(Notice::OpenConflict { device });
    }
    let behind = start.base != Some(head.id.as_str()) && !start.base_unsent;
    (behind && start.mode == SaveMode::Sync && !start.steam_cloud_skipped)
        .then_some(Notice::NotLoaded { device })
}

impl Agent {
    /// The service saw `game` start: says what the person should know, as a notification.
    pub async fn game_started(&self, game: &str) {
        let Ok(heads) = self.heads().await else {
            return;
        };
        let game = &self.scanner.goes_by(game);
        let base = self.store.base(game).await.ok().flatten();
        let pending = self.store.pending().await.unwrap_or_default();
        let start = Start {
            base_unsent: base
                .as_ref()
                .is_some_and(|b| pending.iter().any(|p| p.meta.id == b.version)),
            heads: &heads,
            base: base.as_ref().map(|b| b.version.as_str()),
            mode: self.effective_mode(game).0,
            steam_cloud_skipped: self.scanner.steam_cloud(game) && !self.config.restore_steam_cloud_games,
        };
        match notice(game, &start) {
            Some(Notice::PlayingElsewhere { device }) => self.ui.warn_playing_elsewhere(game, &device).await,
            Some(Notice::OpenConflict { device }) => {
                let body = say!(
                    "Hier und auf {device} wurde ohne Abgleich gespielt; beide Stände sind gesichert. Was du \
                     jetzt spielst, baut auf dem Stand dieses PCs auf. Wählen lässt sich in der Web-UI oder \
                     mit: spielstand-agent conflict \"{game}\" mine|theirs",
                    "The game was played here and on {device} without a sync; both states are saved. What you \
                     play now builds on this PC's state. Choose in the web UI or with: spielstand-agent \
                     conflict \"{game}\" mine|theirs"
                );
                self.ui
                    .info(&say!("{game}: Konflikt offen", "{game}: open conflict"), &body)
                    .await;
            }
            Some(Notice::NotLoaded { device }) => {
                let body = say!(
                    "Der neuere Stand von {device} ist hier nicht geladen, weil das Spiel ohne die Startoption \
                     gestartet wurde. Beende es, ohne zu speichern, dann lädt Spielstand ihn. Spielst du weiter, \
                     bleiben beide Stände erhalten und du wählst danach.",
                    "The newer state of {device} is not loaded here because the game was started without the \
                     launch option. Quit without saving and Spielstand loads it. If you play on, both states \
                     are kept and you choose afterwards."
                );
                self.ui
                    .info(
                        &say!(
                            "{game}: neuerer Stand nicht geladen",
                            "{game}: newer state not loaded"
                        ),
                        &body,
                    )
                    .await;
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spielstand_protocol::HeadSummary;

    fn heads(head: &str) -> HeadsResponse {
        let mut h = HeadsResponse::default();
        h.heads.insert(
            "G".into(),
            HeadSummary {
                id: head.into(),
                content_hash: "h".into(),
                device: "id-deck".into(),
                created_at: chrono::Utc::now(),
                device_name: Some("Steam Deck".into()),
            },
        );
        h
    }

    fn start<'a>(heads: &'a HeadsResponse, base: Option<&'a str>, mode: SaveMode) -> Start<'a> {
        Start {
            heads,
            base,
            mode,
            steam_cloud_skipped: false,
            base_unsent: false,
        }
    }

    #[test]
    fn a_newer_state_that_was_not_loaded_is_said() {
        let h = heads("v2");
        let deck = Some(Notice::NotLoaded {
            device: "Steam Deck".into(),
        });
        assert_eq!(notice("G", &start(&h, Some("v1"), SaveMode::Sync)), deck);
        assert_eq!(
            notice("G", &start(&h, None, SaveMode::Sync)),
            deck,
            "never loaded here"
        );
        assert_eq!(
            notice("G", &start(&h, Some("v2"), SaveMode::Sync)),
            None,
            "in step"
        );
    }

    #[test]
    fn nothing_is_behind_where_nothing_is_loaded() {
        let h = heads("v2");
        assert_eq!(notice("G", &start(&h, Some("v1"), SaveMode::Backup)), None);
        let mut cloud = start(&h, Some("v1"), SaveMode::Sync);
        cloud.steam_cloud_skipped = true;
        assert_eq!(notice("G", &cloud), None);
        assert_eq!(notice("Other", &start(&h, Some("v1"), SaveMode::Sync)), None);
    }

    #[test]
    fn playing_elsewhere_comes_first_then_an_open_conflict() {
        let mut h = heads("v2");
        h.open_branches.push("b1".into());
        assert_eq!(
            notice("G", &start(&h, Some("b1"), SaveMode::Sync)),
            Some(Notice::OpenConflict {
                device: "Steam Deck".into()
            })
        );
        h.playing_elsewhere.insert("G".into(), "Wohnzimmer".into());
        assert_eq!(
            notice("G", &start(&h, Some("b1"), SaveMode::Sync)),
            Some(Notice::PlayingElsewhere {
                device: "Wohnzimmer".into()
            })
        );
    }
}
