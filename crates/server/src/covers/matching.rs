//! Which SteamGridDB game a name means. A wrong cover is worse than the tile, so only an exact
//! match of the normalized name counts (letters and digits, lower case: `normalize_title`, as the
//! agent compares titles), and only when exactly one game has it.

use spielstand_core::normalize_title;

use super::sgdb::Hit;

pub fn unambiguous<'a>(name: &str, hits: &'a [Hit]) -> Option<&'a Hit> {
    let wanted = normalize_title(name);
    if wanted.is_empty() {
        return None;
    }
    let mut exact = hits.iter().filter(|h| normalize_title(&h.name) == wanted);
    match (exact.next(), exact.next()) {
        (Some(hit), None) => Some(hit),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(id: u64, name: &str) -> Hit {
        Hit {
            id,
            name: name.into(),
            verified: true,
            release_date: None,
        }
    }

    #[test]
    fn the_one_exact_match_is_taken_whatever_the_punctuation() {
        let hits = [
            hit(1, "The Legend of Zelda: Tears of the Kingdom – Bonus"),
            hit(2, "The Legend of Zelda™: Tears of the Kingdom"),
        ];
        let found = unambiguous("The Legend of Zelda - Tears of the Kingdom", &hits);
        assert_eq!(found.map(|h| h.id), Some(2));
    }

    #[test]
    fn a_name_two_games_share_or_none_has_is_no_match() {
        let doom = [hit(1, "DOOM"), hit(2, "Doom"), hit(3, "DOOM Eternal")];
        assert_eq!(unambiguous("DOOM", &doom), None);
        assert_eq!(unambiguous("Doom 3", &doom), None);
        // The first suggestion is not a match just because it comes first.
        assert_eq!(unambiguous("Hades", &[hit(1, "Hades II")]), None);
        assert_eq!(unambiguous("™", &[hit(1, "")]), None);
        assert_eq!(unambiguous("Hades", &[]), None);
    }
}
