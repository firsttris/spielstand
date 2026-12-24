//! There is no tray icon on Windows yet. What the service tells the person goes to notifications
//! and the web UI.

use std::sync::Arc;

use tokio::sync::Notify;

use crate::agent::Agent;

/// Nobody asks for a sync here but the live connection, through what this returns.
pub fn spawn(_: &Agent) -> Arc<Notify> {
    Arc::default()
}
