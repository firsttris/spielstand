//! A server that lost its data after it confirmed a version (rebuilt from a mirror that ends
//! earlier, or an older backup put back) does not know what a PC still has. To the decision this
//! PC looks unchanged and only behind. It is the only one with that state, so the state counts as
//! new here: it is uploaded, and if the server has another one, the person chooses. A state the
//! server does have it may still not know to be in use here: it is told, so that retention keeps it.

use spielstand_core::decide::Decision;
use spielstand_protocol::{HeadSummary, Trigger};

use crate::{agent::Agent, client::Standing, store::Base};

impl Agent {
    /// Makes sure that the server has `base` if the disk still holds it and `decision` rests on it.
    /// `true`: it did not, decide again.
    pub(crate) async fn settle_lost(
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
        let stays = match decision {
            Decision::Nothing => true,
            Decision::FastForward { .. } => false,
            _ => return Ok(false),
        };
        match self.client.standing(&base.version).await? {
            Standing::NeverKnown => {
                tracing::warn!(
                    "{game}: the server never had {}, uploading it again",
                    base.version
                );
                self.store.forget_base(game, &base.version).await?;
                Ok(true)
            }
            Standing::There if stays => {
                self.client.report_base(game, &base.version).await?;
                Ok(false)
            }
            // A load does the same before it writes (`restore`).
            Standing::Gone if stays => Ok(self.record_anew(game, Trigger::CatchUp).await?.is_some()),
            // Another PC sent it again (see `kept`), so this server does not know that it is in use
            // here, and for that did not say that it waits for a choice. Only asked: the start of a
            // game does not wait for a report that changes nothing.
            Standing::There => {
                let known = self.client.known(game, &base.content_hash, Some(&base.version));
                let waits = known.await?.is_open_branch;
                if waits {
                    self.client.report_base(game, &base.version).await?;
                }
                Ok(waits)
            }
            Standing::Gone => Ok(false),
        }
    }
}
