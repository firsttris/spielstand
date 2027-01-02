//! Which of a game's files are its settings: the ones the manifest names only as `config`
//! (Ludusavi's `src/resource/manifest.rs`, `Tag`). A file that a path of the saves covers as well, or
//! that no path is known for, counts as a save.

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use ludusavi::resource::manifest::{Game, Tag};

/// The manifest's path without what differs between PCs and launchers: leading placeholders
/// (`<base>/game/cfg` → `game/cfg`), others as any one name.
fn below_anchor(path: &str) -> String {
    let parts = path.split('/').filter(|part| !part.is_empty());
    let parts = parts.skip_while(|part| part.starts_with('<') && part.ends_with('>'));
    let any_name = |part: &str| match part.contains('<') {
        true => "*".to_string(),
        false => part.to_string(),
    };
    parts.map(any_name).collect::<Vec<_>>().join("/")
}

/// Matches the files at and below `paths`, wherever their anchor is. `None` when a path cannot be
/// told: then nothing is known.
fn matcher<'a>(paths: impl Iterator<Item = &'a String>) -> Option<GlobSet> {
    let mut set = GlobSetBuilder::new();
    for path in paths {
        let below = below_anchor(path);
        let patterns = match below.is_empty() {
            true => vec!["**".to_string()],
            false => vec![format!("**/{below}"), format!("**/{below}/**")],
        };
        for pattern in patterns {
            let glob = GlobBuilder::new(&pattern)
                .literal_separator(true)
                .case_insensitive(true)
                .build();
            set.add(glob.ok()?);
        }
    }
    set.build().ok()
}

/// Whether the file at `portable` is one of the settings of `game`.
pub(super) fn is_config(game: &Game, portable: &str) -> bool {
    let only_config = |tags: &std::collections::BTreeSet<Tag>| tags.iter().eq([&Tag::Config]);
    let (config, saves): (Vec<_>, Vec<_>) = game.files.iter().partition(|(_, file)| only_config(&file.tags));
    let covers = |files: Vec<(&String, _)>| matcher(files.into_iter().map(|(path, _)| path));
    match (covers(config), covers(saves)) {
        (Some(config), Some(saves)) => config.is_match(portable) && !saves.is_match(portable),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(yaml: &str) -> Game {
        serde_yaml::from_str(yaml).unwrap()
    }

    /// As in the manifest.
    fn alyx() -> Game {
        game(
            r#"files:
  "<base>/game/hlvr/SAVE/S*": { tags: [save] }
  "<base>/game/hlvr/SAVE/S*/personal.cfg": { tags: [config] }
  "<base>/game/hlvr/cfg": { tags: [config] }"#,
        )
    }

    const ALYX: &str = "<root:steam>/steamapps/common/Half-Life Alyx/game/hlvr";

    #[test]
    fn what_the_manifest_names_as_config_is() {
        for file in ["cfg/video.txt", "cfg/machine_convars_vr.vcfg"] {
            assert!(is_config(&alyx(), &format!("{ALYX}/{file}")), "{file}");
        }
    }

    #[test]
    fn a_file_among_the_saves_or_one_nobody_named_is_not() {
        for file in ["SAVE/S01/quick.sav", "SAVE/S01/personal.cfg", "other/video.txt"] {
            assert!(!is_config(&alyx(), &format!("{ALYX}/{file}")), "{file}");
        }
    }

    #[test]
    fn a_path_for_both_or_without_a_tag_is_for_saves() {
        for tags in ["tags: [save, config]", "tags: []"] {
            let game = game(&format!("files:\n  \"<winAppData>/Game\": {{ {tags} }}"));
            let file = "<prefix>/drive_c/users/<user>/AppData/Roaming/Game/settings.ini";
            assert!(!is_config(&game, file), "{tags}");
        }
    }

    #[test]
    fn a_save_path_that_may_be_anywhere_covers_everything() {
        let game = game("files:\n  \"<base>\": { tags: [save] }\n  \"<base>/cfg\": { tags: [config] }");
        assert!(!is_config(&game, "<root:steam>/steamapps/common/Game/cfg/a.ini"));
    }
}
