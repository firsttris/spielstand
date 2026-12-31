//! The non-Steam games in Steam's library. Ludusavi knows them by the manifest's titles
//! (`SteamShortcuts::scan`, `src/scan/steam.rs`), so they are read again when the games known change,
//! and when Steam writes them.

use std::{
    path::PathBuf,
    sync::{Arc, RwLock},
};

use ludusavi::{
    path::StrictPath,
    scan::{SteamShortcut, SteamShortcuts, TitleFinder},
};

use crate::installs::Fingerprint;

/// The folder `shortcut` starts its game in. None for an AppImage: that is a launcher or an emulator
/// (Heroic adds its games this way), whose folder says nothing about the game.
fn start_dir(shortcut: &SteamShortcut) -> Option<PathBuf> {
    let is_app_image = |exe: &StrictPath| exe.raw().to_lowercase().ends_with(".appimage");
    match shortcut.exe.as_ref().is_some_and(is_app_image) {
        true => None,
        false => shortcut.start_dir.as_ref()?.as_std_path_buf().ok(),
    }
}

/// The start folder of each game, see [`start_dir`].
pub(super) fn start_dirs(shortcuts: &SteamShortcuts) -> Vec<(String, PathBuf)> {
    shortcuts
        .iter()
        .filter_map(|(game, shortcut)| Some((game.to_string(), start_dir(shortcut)?)))
        .collect()
}

#[derive(Default)]
pub(super) struct Shortcuts(RwLock<(Fingerprint, Arc<SteamShortcuts>)>);

impl Shortcuts {
    pub(super) fn get(&self) -> Arc<SteamShortcuts> {
        self.0.read().unwrap().1.clone()
    }

    /// Reads them for the games of `titles`; `written` is when Steam last wrote them.
    pub(super) fn read(&self, written: Fingerprint, titles: &TitleFinder) {
        let shortcuts = Arc::new(SteamShortcuts::scan(titles));
        *self.0.write().unwrap() = (written, shortcuts);
    }

    pub(super) fn is_older_than(&self, written: &Fingerprint) -> bool {
        self.0.read().unwrap().0 != *written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launcher_a_shortcut_starts_is_not_its_game() {
        let folder = |exe: &str| {
            start_dir(&SteamShortcut {
                id: 1,
                start_dir: Some(StrictPath::from(std::env::temp_dir())),
                exe: Some(StrictPath::new(exe)),
            })
        };
        assert_eq!(folder("/home/deck/Applications/Heroic.AppImage"), None);
        assert!(folder("/home/deck/Applications/Hades.exe").is_some());
    }
}
