//! The launcher roots that turn up while the agent runs: a Steam library on a drive that was not
//! mounted at the start, a launcher installed since. Ludusavi looks for them once
//! (`Config::add_common_roots`, `src/resource/config.rs`), when its configuration is loaded.

use std::sync::RwLock;

use ludusavi::resource::config::{Config, Root};

type Find = Box<dyn Fn() -> Vec<Root> + Send + Sync>;

/// The roots `find` found last, besides the ones of the configuration.
pub struct LaterRoots {
    find: Find,
    found: RwLock<Vec<Root>>,
}

impl Default for LaterRoots {
    fn default() -> Self {
        Self::new(Box::new(Vec::new))
    }
}

impl LaterRoots {
    pub fn new(find: Find) -> Self {
        Self {
            find,
            found: RwLock::default(),
        }
    }

    /// The common places of launchers that `config` does not have yet.
    pub fn common(config: Config) -> Self {
        Self::new(Box::new(move || {
            let mut with_new = config.clone();
            with_new.add_common_roots();
            with_new.roots.drain(..config.roots.len());
            with_new.expanded_roots()
        }))
    }

    pub fn get(&self) -> Vec<Root> {
        self.found.read().unwrap().clone()
    }

    /// Looks again; whether that changed anything.
    pub fn look(&self) -> bool {
        let now = (self.find)();
        let mut found = self.found.write().unwrap();
        let changed = *found != now;
        *found = now;
        changed
    }
}
