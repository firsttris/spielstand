//! The non-Steam games in Steam's library. Ludusavi knows them by the manifest's titles
//! (`SteamShortcuts::scan`, `src/scan/steam.rs`), so they are read again when the games known change,
//! and when Steam writes them.

use std::sync::{Arc, RwLock};

use ludusavi::scan::{SteamShortcuts, TitleFinder};

use crate::installs::Fingerprint;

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
