//! The tray icon while the service runs: a StatusNotifierItem on the session bus, so it needs
//! no GUI toolkit. It shows the agent's [`Status`] by icon and tooltip and offers a small menu.
//! It is optional: without a session bus or a panel that shows such items (GNOME without the
//! AppIndicator extension, the Steam Deck's gaming mode, a headless box) the agent runs as
//! before. It only follows changes of the status and of the watcher; it never polls.

mod icon;
mod item;
mod menu;
pub mod view;
mod watcher;

use std::{
    sync::{Arc, RwLock},
    time::Duration,
};

use tokio::sync::{Notify, watch};
use zbus::{Connection, connection::Builder, object_server::SignalEmitter};

use self::{
    item::Item,
    menu::{Menu, Node},
    view::{Action, Context, View, view},
};
use crate::{agent::Agent, status::Status};

/// What is on the bus now; the interfaces read it, the update loop replaces it.
pub struct Shown {
    view: View,
    menu: Vec<Node>,
    revision: u32,
}

type Shared = Arc<RwLock<Shown>>;

/// What a click on a menu entry does; gets the bus connection for the desktop portal.
pub type Clicked = Arc<dyn Fn(Action, Connection) + Send + Sync>;

/// A burst of changes (an outbox of many versions) becomes one update of the icon.
const SETTLE: Duration = Duration::from_millis(300);

/// `SPIELSTAND_TRAY=0` leaves the icon out (the stack's agents, or a PC whose owner does not
/// want it).
fn wanted() -> bool {
    std::env::var("SPIELSTAND_TRAY").map_or(true, |v| v != "0")
}

/// Starts the tray icon of the service and returns what is poked when "sync now" is clicked.
pub fn spawn(agent: &Agent) -> Arc<Notify> {
    let sync_now = Arc::new(Notify::new());
    if !wanted() {
        return sync_now;
    }
    let context = Context {
        server: agent.client.server().to_string(),
        version: env!("CARGO_PKG_VERSION").into(),
    };
    let clicked = clicks(context.server.clone(), sync_now.clone());
    let status = agent.status.subscribe();
    tokio::spawn(async move {
        if let Err(e) = run(Builder::session(), status, context, clicked).await {
            tracing::info!("no tray: {e}");
        }
    });
    sync_now
}

fn clicks(server: String, sync_now: Arc<Notify>) -> Clicked {
    let runtime = tokio::runtime::Handle::current();
    Arc::new(move |action, connection| match action {
        Action::SyncNow => sync_now.notify_one(),
        Action::OpenWebUi => {
            runtime.spawn(open(connection, server.clone()));
        }
    })
}

#[zbus::proxy(
    interface = "org.freedesktop.portal.OpenURI",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait OpenUri {
    #[zbus(name = "OpenURI")]
    fn open_uri(
        &self,
        parent_window: &str,
        uri: &str,
        options: std::collections::HashMap<&str, zbus::Variant<'_>>,
    ) -> zbus::Result<zbus::OwnedObjectPath>;
}

/// Opens the web UI in the browser: through the desktop portal, which runs in the graphical
/// session (the service may have started before it and lack its display), else `xdg-open`.
async fn open(connection: Connection, url: String) {
    let portal = async {
        OpenUriProxy::new(&connection)
            .await?
            .open_uri("", &url, Default::default())
            .await
    };
    if let Err(e) = portal.await {
        tracing::info!("opening {url} through the portal: {e}; trying xdg-open");
        if let Err(e) = tokio::process::Command::new("xdg-open").arg(&url).spawn() {
            tracing::warn!("opening {url}: {e}");
        }
    }
}

fn shown(view: View) -> Shown {
    Shown {
        menu: menu::flatten(&view.menu),
        view,
        revision: 1,
    }
}

/// Puts the icon on the bus `builder` connects to and keeps it in step with `status` until
/// the status or the bus goes away.
pub async fn run(
    builder: Builder<'static>,
    mut status: watch::Receiver<Status>,
    context: Context,
    clicked: Clicked,
) -> zbus::Result<()> {
    let first = view(&status.borrow_and_update(), &context);
    let shared: Shared = Arc::new(RwLock::new(shown(first)));
    let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let connection = builder
        .name(name.clone())
        .serve_at(
            item::PATH,
            Item {
                shown: shared.clone(),
            },
        )
        .serve_at(
            menu::PATH,
            Menu {
                shown: shared.clone(),
                clicked,
            },
        )
        .build()
        .await?;
    let follow = watcher::follow(&connection, &name);
    let update = async {
        while status.changed().await.is_ok() {
            tokio::time::sleep(SETTLE).await;
            let next = view(&status.borrow_and_update(), &context);
            if let Err(e) = publish(&connection, &shared, next).await {
                tracing::debug!("tray: {e}");
            }
        }
        Ok(())
    };
    tokio::select! {
        ended = follow => ended,
        ended = update => ended,
    }
}

/// Replaces what is shown and tells the panel what changed.
async fn publish(connection: &Connection, shared: &Shared, next: View) -> zbus::Result<()> {
    let (before, revision) = {
        let mut shown = shared.write().unwrap();
        if shown.view == next {
            return Ok(());
        }
        let before = shown.view.clone();
        if before.menu != next.menu {
            shown.menu = menu::flatten(&next.menu);
            shown.revision += 1;
        }
        shown.view = next.clone();
        (before, shown.revision)
    };
    let icon = SignalEmitter::new(connection, item::PATH)?;
    if before.look != next.look {
        Item::new_icon(&icon).await?;
        Item::new_attention_icon(&icon).await?;
    }
    if before.attention != next.attention {
        Item::new_status(&icon, item::status(&next)).await?;
    }
    if (&before.title, &before.description) != (&next.title, &next.description) {
        Item::new_tool_tip(&icon).await?;
    }
    if before.menu != next.menu {
        let menu = SignalEmitter::new(connection, menu::PATH)?;
        Menu::layout_updated(&menu, revision, 0).await?;
    }
    Ok(())
}
