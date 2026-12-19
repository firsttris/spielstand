//! What the server knows about covers, as plain data: decisions are pure functions over it.

use std::{collections::BTreeMap, time::Duration};

use super::steam_ids::SteamIds;

/// A game Steam had no cover for is asked again after this long.
pub const MISS_RETRY: Duration = Duration::from_secs(30 * 24 * 3600);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub steam_ids: SteamIds,
    /// Steam app id → file name in the covers folder.
    pub files: BTreeMap<u32, String>,
    /// Steam app id → when the last attempt found nothing (seconds since the epoch).
    pub misses: BTreeMap<u32, u64>,
}

impl Catalog {
    /// The cover file of a game, if one is on disk.
    pub fn file_of(&self, game: &str) -> Option<&str> {
        let id = self.steam_ids.get(game)?;
        self.files.get(id).map(String::as_str)
    }
}

/// The Steam apps among `games` that have no cover yet and were not missed recently, in order.
pub fn due<'a>(catalog: &Catalog, games: impl IntoIterator<Item = &'a str>, now: u64) -> Vec<u32> {
    let mut ids: Vec<u32> = games
        .into_iter()
        .filter_map(|g| catalog.steam_ids.get(g).copied())
        .filter(|id| !catalog.files.contains_key(id))
        .filter(|id| {
            catalog
                .misses
                .get(id)
                .is_none_or(|&at| now.saturating_sub(at) >= MISS_RETRY.as_secs())
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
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
        }
    }

    #[test]
    fn a_game_has_a_cover_when_its_app_has_a_file() {
        let c = catalog();
        assert_eq!(c.file_of("Celeste"), Some("504230.jpg"));
        assert_eq!(c.file_of("Hades"), None);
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
}
