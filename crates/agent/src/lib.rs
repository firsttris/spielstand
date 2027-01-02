//! The Spielstand agent: one per PC. Finds saves with Ludusavi, snapshots before every write,
//! uploads to the server and, for games it synchronises, loads newer states from other PCs.

mod absent;
pub mod agent;
pub mod anchored;
pub mod choices;
pub mod client;
pub mod config;
mod conflicts;
pub mod connection;
pub mod custom;
pub mod daemon;
pub mod desktop;
pub mod disk;
mod each_once;
pub mod emulators;
mod ending;
pub mod engine;
pub mod expiry;
pub mod file_names;
mod flush;
pub mod foreign;
pub mod gate;
pub mod hashes;
mod held_back;
mod home_documents;
pub mod inspect;
pub mod install_folders;
pub mod installs;
pub mod journal;
mod kept;
pub mod lang;
pub mod listings;
pub mod locks;
pub mod lookup;
mod lost;
mod minor;
mod names;
pub mod origin;
mod other_names;
pub mod outbox;
pub mod overview;
pub mod pace;
pub mod pass;
mod place;
pub mod places;
pub mod prefixes;
pub mod report;
pub mod restore;
pub mod roots;
pub mod running;
pub mod settings;
mod settle;
pub mod skill;
mod snapshot;
mod spelled_twice;
mod spelling;
pub mod started;
pub mod status;
pub mod stop;
pub mod store;
mod swap;
pub mod sync;
mod targets;
pub mod text;
#[cfg(unix)]
pub mod tray;
#[cfg(windows)]
#[path = "no_tray.rs"]
pub mod tray;
pub mod unclear;
pub mod update;
pub mod watch;
pub mod wine_index;
mod write;

use std::sync::Arc;

pub use agent::Agent;
pub use sync::{Choice, Mode, Outcome, Silent, Ui};

/// Builds an agent from its saved configuration.
pub async fn open(
    dirs: config::Dirs,
    scanner: Arc<dyn engine::Scanner>,
    ui: Arc<dyn Ui>,
) -> anyhow::Result<Agent> {
    let config = config::AgentConfig::load(&dirs)?;
    let store = store::Store::open(&dirs.db()).await?;
    let client = client::Client::new(&config.server, &config.token);
    let agent = Agent::new(
        dirs,
        config,
        store,
        client,
        scanner,
        ui,
        settings::Sources::from_env(),
    );
    agent.learn_names(None).await;
    Ok(agent)
}
