//! Games the manifest renamed. It keeps the old name as an entry that only says `alias: <new name>`
//! (`Game::alias` in Ludusavi's `src/resource/manifest.rs`), while the places of the saves, the store
//! ids and the install folders are under the new one. A game's name is its key here and on the server:
//! were it the new one from then on, its versions would end and a second game begin.
//!
//! So the name in use stays the key: the manifest is turned around for such a game, its entry under
//! the name in use and the others its aliases. Every PC knows the server's games and gets the same key.

use std::collections::{BTreeMap, BTreeSet};

use ludusavi::resource::manifest::{Game, Manifest};

/// The names games go by, here and on the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UsedNames {
    /// Those with versions.
    pub with_versions: BTreeSet<String>,
    /// Those the settings name: a mode, a prefix.
    pub in_settings: BTreeSet<String>,
}

fn says_only_its_alias(game: &Game) -> bool {
    game.alias.is_some() && game.files.is_empty() && game.registry.is_empty()
}

/// Which of the names of one game is its key. The new one if both have versions (an agent before this
/// began a second game): that is where its versions have gone since.
fn key<'a>(primary: &'a str, aliases: &[&'a str], used: &UsedNames) -> &'a str {
    let names = || std::iter::once(primary).chain(aliases.iter().copied());
    [&used.with_versions, &used.in_settings]
        .into_iter()
        .find_map(|used| names().find(|name| used.contains(*name)))
        .unwrap_or(primary)
}

/// Every other name of a renamed game → its key. A name in `own` is a game of its own.
pub(super) fn keys(
    manifest: &Manifest,
    used: &UsedNames,
    own: &BTreeSet<String>,
) -> BTreeMap<String, String> {
    // Follows chains, and ends in a circle (`Manifest::aliases`).
    let primaries = manifest.aliases();
    let mut games: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (alias, primary) in &primaries {
        if says_only_its_alias(&manifest.0[alias]) && !own.contains(alias) {
            games.entry(primary).or_default().push(alias);
        }
    }
    games
        .into_iter()
        .flat_map(|(primary, mut aliases)| {
            aliases.sort_unstable();
            let key = key(primary, &aliases, used);
            aliases.push(primary);
            aliases.retain(|name| *name != key);
            aliases
                .into_iter()
                .map(|name| (name.to_string(), key.to_string()))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// `manifest` with each renamed game under its key (see [`keys`]).
pub(super) fn renamed(mut manifest: Manifest, keys: &BTreeMap<String, String>) -> Manifest {
    for (name, key) in keys {
        let Some(entry) = manifest.0.remove(name) else {
            continue;
        };
        if entry.alias.is_none() {
            let mut game = entry;
            // A game's name counts as the name of its folder too.
            game.install_dir.insert(name.clone(), Default::default());
            manifest.0.insert(key.clone(), game);
        }
        let alias = Game {
            alias: Some(key.clone()),
            ..Default::default()
        };
        manifest.0.insert(name.clone(), alias);
    }
    manifest
}

#[cfg(test)]
mod tests {
    use ludusavi::resource::ResourceFile;

    use super::*;

    fn manifest(text: &str) -> Manifest {
        Manifest::load_from_string(text).unwrap()
    }

    fn names(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn found(manifest: &Manifest, versions: &[&str], settings: &[&str]) -> Vec<(String, String)> {
        let used = UsedNames {
            with_versions: names(versions),
            in_settings: names(settings),
        };
        keys(manifest, &used, &BTreeSet::new()).into_iter().collect()
    }

    fn pairs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    const TWICE: &str = "Newest: { files: { <home>/x: {} }, steam: { id: 7 } }\n\
                         New: { alias: Newest }\nOld: { alias: New }\n";

    #[test]
    fn the_name_in_use_is_the_key() {
        let m = manifest(TWICE);
        assert_eq!(
            found(&m, &[], &[]),
            pairs(&[("New", "Newest"), ("Old", "Newest")])
        );
        assert_eq!(
            found(&m, &["Old"], &[]),
            pairs(&[("New", "Old"), ("Newest", "Old")])
        );
        assert_eq!(
            found(&m, &["Old"], &["New"]),
            pairs(&[("New", "Old"), ("Newest", "Old")])
        );
        assert_eq!(
            found(&m, &[], &["New"]),
            pairs(&[("Newest", "New"), ("Old", "New")])
        );
        assert_eq!(
            found(&m, &["Old", "Newest"], &[]),
            pairs(&[("New", "Newest"), ("Old", "Newest")])
        );
    }

    #[test]
    fn what_leads_nowhere_or_has_places_of_its_own_is_no_other_name() {
        let m = manifest(
            "A: { alias: B }\nB: { alias: A }\nC: { alias: Gone }\nD: { files: { <home>/d: {} } }\n\
             E: { alias: D, files: { <home>/e: {} } }\nF: { alias: D }\n",
        );
        assert_eq!(found(&m, &["A", "C", "E"], &[]), pairs(&[("F", "D")]));
        let own = keys(&m, &UsedNames::default(), &names(&["F"]));
        assert!(own.is_empty(), "a custom game took the name");
    }

    #[test]
    fn the_entry_moves_to_the_key_and_the_others_lead_there() {
        let m = manifest(TWICE);
        let used = UsedNames {
            with_versions: names(&["Old"]),
            ..Default::default()
        };
        let turned = renamed(m.clone(), &keys(&m, &used, &BTreeSet::new()));
        let old = &turned.0["Old"];
        assert_eq!(
            (&old.files, &old.steam),
            (&m.0["Newest"].files, &m.0["Newest"].steam)
        );
        assert!(old.install_dir.contains_key("Newest"));
        assert_eq!(turned.map_steam_ids_to_names()[&7], "Old");
        let aliases: BTreeMap<String, String> = turned.aliases().into_iter().collect();
        let led = [("New", "Old"), ("Newest", "Old")].map(|(a, b)| (a.to_string(), b.to_string()));
        assert_eq!(aliases, led.into());
        assert_eq!(turned.0.len(), 3);
    }
}
