//! What the server knows about covers, as plain data: decisions are pure functions over it.
//!
//! A game's cover is, in this order: one chosen by hand (or none, if the person removed it);
//! Steam's, shared by every game with that Steam id; one SteamGridDB gave for this game.

use std::{collections::BTreeMap, time::Duration};

use serde::{Deserialize, Serialize};
use spielstand_protocol::CoverOrigin;

use super::steam_ids::SteamIds;

/// A game a source had no cover for is asked again after this long.
pub const MISS_RETRY: Duration = Duration::from_secs(30 * 24 * 3600);

/// A cover that belongs to one game, not to a Steam app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum GameCover {
    /// Found by the automatic fetch on SteamGridDB.
    Found { file: String },
    /// Chosen by hand; the automatic fetch leaves the game alone.
    Chosen { file: String },
    /// Removed by hand: the tile with initials, and nothing is fetched.
    Removed,
}

impl GameCover {
    fn file(&self) -> Option<&str> {
        match self {
            Self::Found { file } | Self::Chosen { file } => Some(file),
            Self::Removed => None,
        }
    }

    fn by_hand(&self) -> bool {
        !matches!(self, Self::Found { .. })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub steam_ids: SteamIds,
    /// Steam app id → file name in the covers folder.
    pub files: BTreeMap<u32, String>,
    /// Steam app id → when the last attempt found nothing (seconds since the epoch).
    pub misses: BTreeMap<u32, u64>,
    /// Game → its own cover.
    pub games: BTreeMap<String, GameCover>,
    /// Game → when SteamGridDB last had nothing for it.
    pub sgdb_misses: BTreeMap<String, u64>,
}

impl Catalog {
    fn steam_file(&self, game: &str) -> Option<&str> {
        let id = self.steam_ids.get(game)?;
        self.files.get(id).map(String::as_str)
    }

    /// The cover file of a game, if one is on disk.
    pub fn file_of(&self, game: &str) -> Option<&str> {
        match self.games.get(game) {
            Some(own) if own.by_hand() => own.file(),
            own => self.steam_file(game).or_else(|| own.and_then(GameCover::file)),
        }
    }

    pub fn origin_of(&self, game: &str) -> CoverOrigin {
        match self.games.get(game) {
            Some(GameCover::Chosen { .. }) => CoverOrigin::Chosen,
            Some(GameCover::Removed) => CoverOrigin::Removed,
            _ if self.steam_file(game).is_some() => CoverOrigin::Steam,
            Some(GameCover::Found { .. }) => CoverOrigin::SteamGridDb,
            None => CoverOrigin::None,
        }
    }

    /// Whether a game's own cover is this file.
    pub fn uses(&self, file: &str) -> bool {
        self.games.values().any(|own| own.file() == Some(file))
    }

    /// Records what the automatic fetch found, unless the person chose meanwhile; whether it
    /// was kept (if not, its file is not needed).
    pub fn found(&mut self, game: &str, file: String) -> bool {
        if self.games.get(game).is_some_and(GameCover::by_hand) {
            return false;
        }
        self.games.insert(game.to_string(), GameCover::Found { file });
        self.sgdb_misses.remove(game);
        true
    }

    /// The person's choice: a picture, or none. Returns the file that is no longer used.
    pub fn choose(&mut self, game: &str, file: Option<String>) -> Option<String> {
        let chosen = match file {
            Some(file) => GameCover::Chosen { file },
            None => GameCover::Removed,
        };
        let old = self.games.insert(game.to_string(), chosen.clone())?;
        old.file()
            .filter(|f| Some(*f) != chosen.file())
            .map(str::to_string)
    }

    /// Back to the automatic fetch, which tries the game again soon. Returns the file no
    /// longer used.
    pub fn automatic(&mut self, game: &str) -> Option<String> {
        self.sgdb_misses.remove(game);
        let old = self.games.remove(game)?;
        old.file().map(str::to_string)
    }
}

/// Whether a miss at `at` is old enough to ask again.
fn retry_due(at: Option<&u64>, now: u64) -> bool {
    at.is_none_or(|&at| now.saturating_sub(at) >= MISS_RETRY.as_secs())
}

/// The Steam apps among `games` that have no cover yet and were not missed recently, in order.
/// Games whose cover was chosen or removed by hand are left out.
pub fn due<'a>(catalog: &Catalog, games: impl IntoIterator<Item = &'a str>, now: u64) -> Vec<u32> {
    let mut ids: Vec<u32> = games
        .into_iter()
        .filter(|g| !catalog.games.get(*g).is_some_and(GameCover::by_hand))
        .filter_map(|g| catalog.steam_ids.get(g).copied())
        .filter(|id| !catalog.files.contains_key(id))
        .filter(|id| retry_due(catalog.misses.get(id), now))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// A game to ask SteamGridDB about: by its Steam id when it has one, else by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub game: String,
    pub steam: Option<u32>,
    pub name: Option<String>,
}

/// The games SteamGridDB is asked about: no cover of their own, none from Steam, and Steam was
/// asked first if the game is on Steam. `games` gives each game's name to search for; a game
/// without one (a Switch title id nobody named) is only looked up by Steam id.
pub fn due_sgdb<'a>(
    catalog: &Catalog,
    games: impl IntoIterator<Item = (&'a str, Option<&'a str>)>,
    now: u64,
) -> Vec<Wanted> {
    games
        .into_iter()
        .filter(|(game, _)| !catalog.games.contains_key(*game) && catalog.steam_file(game).is_none())
        .filter(|(game, _)| retry_due(catalog.sgdb_misses.get(*game), now))
        .filter_map(|(game, name)| {
            let steam = catalog.steam_ids.get(game).copied();
            if steam.is_some_and(|id| !catalog.misses.contains_key(&id)) {
                return None; // Steam first.
            }
            let name = name.map(str::trim).filter(|n| !n.is_empty());
            (steam.is_some() || name.is_some()).then(|| Wanted {
                game: game.to_string(),
                steam,
                name: name.map(str::to_string),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Catalog {
        Catalog {
            steam_ids: BTreeMap::from([
                ("Hades".into(), 1145360),
                ("Celeste".into(), 504230),
                ("Stardew Valley".into(), 413150),
                ("Hades (copy)".into(), 1145360),
            ]),
            files: BTreeMap::from([(504230, "504230.jpg".into())]),
            misses: BTreeMap::from([(413150, 1_000)]),
            games: BTreeMap::new(),
            sgdb_misses: BTreeMap::new(),
        }
    }

    #[test]
    fn a_game_has_a_cover_when_its_app_has_a_file() {
        let c = catalog();
        assert_eq!(c.file_of("Celeste"), Some("504230.jpg"));
        assert_eq!(c.origin_of("Celeste"), CoverOrigin::Steam);
        assert_eq!(c.file_of("Hades"), None);
        assert_eq!(c.origin_of("Hades"), CoverOrigin::None);
        assert_eq!(c.file_of("Switch 0100F2C0115B6000"), None);
    }

    #[test]
    fn only_games_without_a_cover_and_without_a_recent_miss_are_due() {
        let c = catalog();
        let games = [
            "Hades",
            "Hades (copy)",
            "Celeste",
            "Stardew Valley",
            "Pixel Quest",
        ];
        assert_eq!(due(&c, games, 2_000), vec![1145360]);
        let month_later = 1_000 + MISS_RETRY.as_secs();
        assert_eq!(due(&c, games, month_later), vec![413150, 1145360]);
    }

    #[test]
    fn steam_comes_first_then_steamgriddb_for_everything_else() {
        let mut c = catalog();
        let names = [
            ("Hades", Some("Hades")),
            ("Celeste", Some("Celeste")),
            ("Stardew Valley", Some("Stardew Valley")),
            ("Pixel Quest", Some("Pixel Quest")),
            (
                "Switch 0100F2C0115B6000",
                Some("The Legend of Zelda: Tears of the Kingdom"),
            ),
            ("Switch 0100000000099000", None),
            ("Blank", Some("  ")),
        ];
        let wanted = |c: &Catalog, now| -> Vec<String> {
            due_sgdb(c, names, now).into_iter().map(|w| w.game).collect()
        };
        // Hades waits for Steam, Celeste has Steam's cover, the unnamed title has nothing to go by.
        assert_eq!(
            wanted(&c, 2_000),
            ["Stardew Valley", "Pixel Quest", "Switch 0100F2C0115B6000"]
        );
        let stardew = due_sgdb(&c, names, 2_000).remove(0);
        assert_eq!(stardew.steam, Some(413150));

        assert!(c.found("Pixel Quest", "a.png".into()));
        c.sgdb_misses.insert("Stardew Valley".into(), 2_000);
        assert_eq!(wanted(&c, 2_001), ["Switch 0100F2C0115B6000"]);
        assert_eq!(
            wanted(&c, 2_000 + MISS_RETRY.as_secs()),
            ["Stardew Valley", "Switch 0100F2C0115B6000"]
        );
        assert_eq!(c.origin_of("Pixel Quest"), CoverOrigin::SteamGridDb);
    }

    #[test]
    fn a_choice_by_hand_is_never_replaced_by_the_automatic_fetch() {
        let mut c = catalog();
        assert!(c.found("Pixel Quest", "auto.png".into()));
        assert_eq!(
            c.choose("Pixel Quest", Some("mine.png".into())),
            Some("auto.png".into())
        );
        assert!(!c.found("Pixel Quest", "auto2.png".into()));
        assert_eq!(c.file_of("Pixel Quest"), Some("mine.png"));
        assert_eq!(c.origin_of("Pixel Quest"), CoverOrigin::Chosen);

        // Even over Steam's cover, and removing it leaves the tile.
        assert_eq!(c.choose("Celeste", Some("other.png".into())), None);
        assert_eq!(c.file_of("Celeste"), Some("other.png"));
        assert_eq!(c.choose("Celeste", None), Some("other.png".into()));
        assert_eq!(c.file_of("Celeste"), None);
        assert_eq!(c.origin_of("Celeste"), CoverOrigin::Removed);
        assert!(due(&c, ["Celeste"], u64::MAX).is_empty());
        assert!(due_sgdb(&c, [("Celeste", Some("Celeste"))], u64::MAX).is_empty());

        // Choosing the same picture again keeps its file.
        assert_eq!(c.choose("Pixel Quest", Some("mine.png".into())), None);

        // Back to automatic: Steam's again, and SteamGridDB is asked again soon.
        assert_eq!(c.automatic("Celeste"), None);
        assert_eq!(c.file_of("Celeste"), Some("504230.jpg"));
        c.sgdb_misses.insert("Pixel Quest".into(), 5);
        assert_eq!(c.automatic("Pixel Quest"), Some("mine.png".into()));
        assert!(c.sgdb_misses.is_empty());
        assert_eq!(due_sgdb(&c, [("Pixel Quest", Some("Pixel Quest"))], 6).len(), 1);
    }
}
