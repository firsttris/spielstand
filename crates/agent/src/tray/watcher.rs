//! Registering with the panel: the `org.kde.StatusNotifierWatcher` on the session bus lists the
//! items the tray shows. It may come after the agent (the service starts before the panel), go
//! (gaming mode on the Steam Deck, a panel restart) and come back. The agent follows the bus's
//! `NameOwnerChanged` signal for it and registers each time it appears: no polling, no retries.
//! Spec: <https://www.freedesktop.org/wiki/Specifications/StatusNotifierItem/StatusNotifierWatcher/>.

use futures::StreamExt;
use zbus::{Connection, fdo::DBusProxy, names::BusName, proxy::CacheProperties};

pub const NAME: &str = "org.kde.StatusNotifierWatcher";

#[zbus::proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher"
)]
trait Watcher {
    fn register_status_notifier_item(&self, service: &str) -> zbus::Result<()>;
}

async fn register(connection: &Connection, item: &str) {
    let registered = async {
        WatcherProxy::builder(connection)
            // Reading the properties is not allowed in some sandboxes, and none are needed
            .cache_properties(CacheProperties::No)
            .build()
            .await?
            .register_status_notifier_item(item)
            .await
    };
    match registered.await {
        Ok(()) => tracing::info!("tray icon shown"),
        Err(e) => tracing::warn!("tray icon: the panel refused it: {e}"),
    }
}

/// Registers `item` (this connection's well-known name) whenever a watcher appears; returns
/// when the bus goes away.
pub async fn follow(connection: &Connection, item: &str) -> zbus::Result<()> {
    let bus = DBusProxy::new(connection).await?;
    // Listening first, so a watcher that appears right now is not missed between the two
    let mut owners = bus.receive_name_owner_changed_with_args(&[(0, NAME)]).await?;
    if bus.name_has_owner(BusName::try_from(NAME)?).await? {
        register(connection, item).await;
    } else {
        tracing::info!("no tray: no panel with a tray on the session bus, waiting for one");
    }
    while let Some(change) = owners.next().await {
        if change.args()?.new_owner().is_some() {
            register(connection, item).await;
        } else {
            tracing::info!("tray: the panel went away, waiting for it to come back");
        }
    }
    Ok(())
}
