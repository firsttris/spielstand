//! What the cover jobs share while the server runs: the wake-up for the worker, whether
//! SteamGridDB refused the key, the grids the picker listed and the order of writes.

use std::{
    collections::BTreeMap,
    sync::{Mutex, atomic::AtomicBool},
};

use tokio::sync::Notify;

use super::sgdb::Grid;

/// At most this many listed grids are remembered for thumbnails and choices.
const MAX_GRIDS: usize = 2_000;

#[derive(Default)]
pub struct Runtime {
    /// Poked when the key changes or a game goes back to automatic, so covers come soon.
    pub wake: Notify,
    /// SteamGridDB answered 401 for the key last used.
    pub rejected: AtomicBool,
    /// Grid id → where its picture and thumbnail are. The browser names only the id, so it can
    /// never make the server fetch an address of its choosing.
    grids: Mutex<BTreeMap<u64, Grid>>,
    /// Held while the games' own covers are written, so two writers cannot swap their order.
    pub persist: tokio::sync::Mutex<()>,
    /// Held while a game's own cover file is written and recorded, or checked and removed: the
    /// automatic fetch and a choice by hand can name the same file.
    pub files: tokio::sync::Mutex<()>,
}

impl Runtime {
    pub fn remember(&self, grids: &[Grid]) {
        let mut known = self.grids.lock().unwrap();
        if known.len() + grids.len() > MAX_GRIDS {
            known.clear();
        }
        known.extend(grids.iter().map(|g| (g.id, g.clone())));
    }

    pub fn grid(&self, id: u64) -> Option<Grid> {
        self.grids.lock().unwrap().get(&id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(id: u64) -> Grid {
        Grid {
            id,
            url: format!("https://cdn2.steamgriddb.com/grid/{id}.png"),
            thumb: format!("https://cdn2.steamgriddb.com/thumb/{id}.png"),
            width: 600,
            height: 900,
        }
    }

    #[test]
    fn listed_grids_are_remembered_within_a_bound() {
        let runtime = Runtime::default();
        runtime.remember(&[grid(1), grid(2)]);
        assert_eq!(runtime.grid(2), Some(grid(2)));
        assert_eq!(runtime.grid(3), None);
        let many: Vec<_> = (10..10 + MAX_GRIDS as u64)
            .collect::<Vec<_>>()
            .into_iter()
            .map(grid)
            .collect();
        runtime.remember(&many);
        assert_eq!(runtime.grid(1), None);
        assert!(runtime.grid(10).is_some());
        assert!(runtime.grids.lock().unwrap().len() <= MAX_GRIDS);
    }
}
