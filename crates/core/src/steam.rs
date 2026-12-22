//! Steam's libraries: a game is in one of them, `<library>/steamapps/common/<its folder>`.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use crate::portable::Unplaced;

const GAMES: &str = "steamapps/common/";

/// The part of a path below a Steam library that is the game's own folder, and the rest.
pub(crate) fn split_at_game(rest: &str) -> Option<(&str, &str)> {
    let game = rest.strip_prefix(GAMES)?;
    let end = game.find('/').unwrap_or(game.len());
    (end > 0).then(|| rest.split_at(GAMES.len() + end))
}

/// The anchor and the folder a portable path in a store root belongs to (the game's own folder in
/// a Steam library, else the root), and the path below it.
pub fn split_at_root(portable: &str) -> Option<(&str, &str)> {
    let end = portable.strip_prefix("<root:")?.find('>')? + "<root:>".len();
    let rest = &portable[end..];
    let inner = rest.trim_start_matches('/');
    let at = split_at_game(inner).map_or(end, |(game, _)| end + rest.len() - inner.len() + game.len());
    Some(portable.split_at(at))
}

/// Steam's record of the game installed in `library` as `common/<dir>` (`appmanifest_<id>.acf`).
fn has_record(library: &Path, dir: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(library.join("steamapps")) else {
        return false;
    };
    let names_dir = |text: &str| {
        text.lines().any(|line| {
            let mut words = line.split('"').filter(|w| !w.trim().is_empty());
            words
                .next()
                .is_some_and(|key| key.eq_ignore_ascii_case("installdir"))
                && words.next() == Some(dir)
        })
    };
    entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "acf"))
        .any(|e| std::fs::read_to_string(e.path()).is_ok_and(|text| names_dir(&text)))
}

/// The library a game is in: the one Steam's records name, else the only one with its folder.
/// Writing into any other would make a second save nobody plays with.
pub(crate) fn library_of<'a>(libraries: &[&'a PathBuf], game: &str) -> Result<&'a PathBuf, Unplaced> {
    let mut real = BTreeSet::new();
    let with_folder: Vec<&PathBuf> = libraries
        .iter()
        .copied()
        .filter(|l| l.join(game).is_dir())
        // One library under two names (`~/.steam/steam` is a link) is one.
        .filter(|l| real.insert(std::fs::canonicalize(l.join(game)).ok()))
        .collect();
    match with_folder.as_slice() {
        [] => Err(Unplaced::NotInstalled(game.to_string())),
        [only] => Ok(only),
        several => {
            let dir = game.strip_prefix(GAMES).unwrap_or(game);
            let mut recorded = several.iter().filter(|l| has_record(l, dir));
            match (recorded.next(), recorded.next()) {
                (Some(only), None) => Ok(only),
                _ => Err(Unplaced::Several(several.iter().map(|l| l.join(game)).collect())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDIE: &str = "steamapps/common/Indie";

    fn libraries(dir: &Path, with_the_game: &[usize]) -> Vec<PathBuf> {
        let all = ["a", "b"].map(|name| dir.join(name)).to_vec();
        for library in &all {
            std::fs::create_dir_all(library.join("steamapps/common")).unwrap();
        }
        for n in with_the_game {
            std::fs::create_dir_all(all[*n].join(INDIE)).unwrap();
        }
        all
    }

    fn found(libraries: &[PathBuf]) -> Result<PathBuf, Unplaced> {
        library_of(&libraries.iter().collect::<Vec<_>>(), INDIE).cloned()
    }

    #[test]
    fn a_games_folder_is_split_off() {
        assert_eq!(split_at_game("steamapps/common/Indie/a/b"), Some((INDIE, "/a/b")));
        assert_eq!(split_at_game(INDIE), Some((INDIE, "")));
        for other in ["steamapps/common/", "steamapps/compatdata/1/pfx", "userdata/1"] {
            assert_eq!(split_at_game(other), None, "{other}");
        }
    }

    #[test]
    fn a_game_is_in_the_library_with_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let all = libraries(dir.path(), &[1]);
        assert_eq!(found(&all), Ok(all[1].clone()));
        let dir = tempfile::tempdir().unwrap();
        let none = libraries(dir.path(), &[]);
        assert_eq!(found(&none), Err(Unplaced::NotInstalled(INDIE.into())));
    }

    #[test]
    fn a_folder_left_behind_does_not_count_when_steam_has_a_record() {
        let dir = tempfile::tempdir().unwrap();
        let all = libraries(dir.path(), &[0, 1]);
        let both = all.iter().map(|l| l.join(INDIE)).collect();
        assert_eq!(found(&all), Err(Unplaced::Several(both)));
        let record = |library: &Path, name: &str, dir: &str| {
            let text = format!("\"AppState\"\n{{\n\t\"installdir\"\t\t\"{dir}\"\n}}\n");
            std::fs::write(library.join("steamapps").join(name), text).unwrap();
        };
        record(&all[0], "appmanifest_1.acf", "Indie 2");
        record(&all[1], "appmanifest_2.acf", "Indie");
        assert_eq!(found(&all), Ok(all[1].clone()));
    }

    #[cfg(unix)]
    #[test]
    fn one_library_under_two_names_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut all = libraries(dir.path(), &[0]);
        all[1] = dir.path().join("link");
        std::os::unix::fs::symlink(&all[0], &all[1]).unwrap();
        assert_eq!(found(&all), Ok(all[0].clone()));
    }

    #[test]
    fn a_path_in_a_store_root_is_split_at_the_games_folder() {
        for (path, at) in [
            (
                "<root:steam>/steamapps/common/Indie/Saves/1",
                "<root:steam>/steamapps/common/Indie",
            ),
            ("<root:steam>/userdata/1/save", "<root:steam>"),
            ("<root:games>/Indie/save", "<root:games>"),
        ] {
            assert_eq!(split_at_root(path), Some((at, &path[at.len()..])));
        }
        assert_eq!(split_at_root("<home>/a"), None);
    }
}
