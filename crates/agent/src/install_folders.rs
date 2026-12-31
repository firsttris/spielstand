//! The folders a running game is recognised by.

use std::path::{Path, PathBuf};

use crate::{
    agent::{Agent, InstallDirs},
    disk::real_path,
};

/// `dir` lies above the folder of another game than `game`: a folder of games, not the game's own.
fn holds_another(game: &str, dir: &Path, installs: &InstallDirs) -> bool {
    let mut others = installs.iter().filter(|(other, _)| other != game);
    others.any(|(_, folder)| folder != dir && folder.starts_with(dir))
}

/// `dirs` with the real path of each one reached through a link: a process shows either.
fn with_real_paths(dirs: InstallDirs) -> InstallDirs {
    let real: InstallDirs = dirs
        .iter()
        .map(|(game, dir)| (game.clone(), real_path(dir)))
        .filter(|entry| !dirs.contains(entry))
        .collect();
    dirs.into_iter().chain(real).collect()
}

impl Agent {
    /// Install folders to recognise running games: the launchers', Laufzeit's (the folder of each
    /// game's `.exe`, under the manifest's name for it) and those of non-Steam games in Steam.
    pub fn install_dirs(&self) -> InstallDirs {
        let mut dirs = self.scanner.install_dirs();
        for game in self.sources.laufzeit_games().unwrap_or_default() {
            let Some(folder) = game.exe.parent().filter(|f| f.components().count() > 1) else {
                continue;
            };
            let name = self.scanner.find_title(&game.name).unwrap_or(game.name.clone());
            dirs.push((name, folder.to_path_buf()));
        }
        let mut shortcuts: Vec<(String, PathBuf)> = self.scanner.shortcut_dirs();
        shortcuts.retain(|entry| !dirs.contains(entry));
        dirs.extend(shortcuts.clone());
        let too_wide = |(game, dir): &(String, PathBuf)| {
            shortcuts.contains(&(game.clone(), dir.clone())) && holds_another(game, dir, &dirs)
        };
        let own = dirs.iter().filter(|entry| !too_wide(entry)).cloned().collect();
        with_real_paths(own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_of_games_is_not_one_game() {
        let installs: InstallDirs = [("Hades", "/g/Hades"), ("Celeste", "/g/Celeste")]
            .map(|(game, dir)| (game.to_string(), PathBuf::from(dir)))
            .into();
        assert!(holds_another("Hades", Path::new("/g"), &installs));
        assert!(!holds_another("Hades", Path::new("/g/Hades"), &installs));
        assert!(
            !holds_another("Doom", Path::new("/g/Hades"), &installs),
            "the same folder"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_known_by_both_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let root = real_path(tmp.path());
        let (real, link) = (root.join("real"), root.join("link"));
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let entry = |dir: &Path| ("Hades".to_string(), dir.to_path_buf());
        assert_eq!(with_real_paths(vec![entry(&link)]), [entry(&link), entry(&real)]);
        assert_eq!(with_real_paths(vec![entry(&real)]), [entry(&real)]);
    }
}
