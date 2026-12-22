//! A pass over many games (the catch-up, the games due after save changes, newly found games)
//! shares what every game would otherwise fetch for itself: the server's heads, which hold every
//! game's, and the scanner's listing of the Wine prefixes (`engine::ScanPass`).
//!
//! The heads are fetched again once this agent changed a base or its outbox since (a version
//! uploaded or loaded can move a head), and after a minute: a decision never rests on heads older
//! than what this process itself did. What another process of this PC did (the launch wrapper)
//! is not seen that way, so a flow that would load a head, or ask about it, asks the server
//! again first (`sync`). What other PCs did in between the server's compare-and-swap
//! catches, as it does for one game. A flow that fails drops them: the server may be gone, and
//! the next game asks it again (and keeps its changes offline if it is).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use spielstand_protocol::HeadsResponse;
use tokio::sync::Mutex;

use crate::{agent::Agent, engine::ScanPass};

/// How long heads are used at most.
const HEADS_FOR: Duration = Duration::from_secs(60);

struct Fetched {
    /// The server they came from.
    server: String,
    /// `Store::changes` before they were fetched.
    changes: u64,
    at: Instant,
    heads: Arc<HeadsResponse>,
}

pub struct Pass {
    heads: Mutex<Option<Fetched>>,
    _scan: ScanPass,
}

impl Agent {
    pub fn pass(&self) -> Pass {
        Pass {
            heads: Mutex::default(),
            _scan: ScanPass::new(self.scanner.clone()),
        }
    }

    /// The server's heads, and whether they are from now: fetched, or the pass's if they still
    /// fit.
    pub(crate) async fn heads_in(&self, pass: Option<&Pass>) -> anyhow::Result<(Arc<HeadsResponse>, bool)> {
        let Some(pass) = pass else {
            return Ok((Arc::new(self.client.heads().await?), true));
        };
        let mut fetched = pass.heads.lock().await;
        let changes = self.store.changes();
        if let Some(f) = fetched.as_ref()
            && f.server == self.client.server()
            && f.changes == changes
            && f.at.elapsed() < HEADS_FOR
        {
            return Ok((f.heads.clone(), false));
        }
        let heads = Arc::new(self.client.heads().await?);
        *fetched = Some(Fetched {
            server: self.client.server().to_string(),
            changes,
            at: Instant::now(),
            heads: heads.clone(),
        });
        Ok((heads, true))
    }
}

impl Pass {
    /// The next game fetches the heads again.
    pub(crate) async fn forget_heads(&self) {
        *self.heads.lock().await = None;
    }
}
