//! A server that lost its data after it confirmed a version (rebuilt from a mirror that ends
//! earlier, or an older backup put back) does not know what a PC still has. To the decision this
//! PC looks unchanged and only behind. It is the only one with that state, so the state counts as
//! new here: it is uploaded, and if the server has another one, the person chooses.

use spielstand_core::decide::Decision;
use spielstand_protocol::HeadSummary;

use crate::{agent::Agent, store::Base};

impl Agent {
    /// Forgets `base` if the disk still holds it, `decision` rests on it and the server says that
    /// it never had it. `true`: decide again.
    pub(crate) async fn forget_never_known(
        &self,
        game: &str,
        (base, disk): (&Base, Option<&str>),
        head: Option<&HeadSummary>,
        decision: &Decision,
    ) -> anyhow::Result<bool> {
        let unchanged = disk == Some(base.content_hash.as_str());
        let elsewhere = head.is_none_or(|h| h.id != base.version && h.content_hash != base.content_hash);
        // An empty version: based on nothing the server knows already (`Store::forget_refused`)
        if !unchanged || !elsewhere || base.version.is_empty() {
            return Ok(false);
        }
        let known = match decision {
            // Right before the disk is written to: asked every time.
            Decision::FastForward { .. } => self.server_had(&base.version).await?,
            Decision::Nothing => {
                self.confirmed.lock().unwrap().contains(&base.version)
                    || self.server_had(&base.version).await?
            }
            _ => true,
        };
        if !known {
            tracing::warn!(
                "{game}: the server never had {}, uploading it again",
                base.version
            );
            self.store.forget_base(game, &base.version).await?;
        }
        Ok(!known)
    }

    async fn server_had(&self, version: &str) -> anyhow::Result<bool> {
        let had = self.client.had(version).await?;
        if had {
            self.confirmed.lock().unwrap().insert(version.to_string());
        }
        Ok(had)
    }

    /// The connection was away: the server may have other data now.
    pub fn connected_again(&self) {
        self.confirmed.lock().unwrap().clear();
    }
}
