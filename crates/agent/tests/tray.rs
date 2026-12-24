//! The tray icon against a private session bus (`dbus-daemon`) and a stand-in for the panel's
//! StatusNotifierWatcher: it waits for a panel that comes later, registers again after the
//! panel restarted, shows the status and reports menu clicks. What a real panel draws is not
//! covered here.
//! For Linux only.

#![cfg(unix)]

use std::{
    collections::HashMap,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures::StreamExt;
use spielstand_agent::{
    lang::pick,
    status::Status,
    tray::{
        self,
        view::{Action, Context},
    },
};
use tokio::sync::{mpsc, watch};
use zbus::{Connection, OwnedVariant, Proxy, Variant, connection::Builder, proxy::CacheProperties};

struct Bus {
    daemon: Child,
    address: String,
    _dir: tempfile::TempDir,
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// A session bus of its own, or `None` where `dbus-daemon` is missing (not in CI: there the
/// test must run).
fn private_bus() -> Option<Bus> {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("bus");
    let config = dir.path().join("bus.conf");
    std::fs::write(
        &config,
        format!(
            r#"<busconfig>
  <type>session</type>
  <listen>unix:path={}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>"#,
            socket.display()
        ),
    )
    .unwrap();
    let daemon = match Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--nopidfile"])
        .stdout(Stdio::null())
        .spawn()
    {
        Ok(daemon) => daemon,
        Err(e) if std::env::var_os("CI").is_none() => {
            eprintln!("skipped: no dbus-daemon ({e})");
            return None;
        }
        Err(e) => panic!("CI needs dbus-daemon: {e}"),
    };
    for _ in 0..100 {
        if Path::new(&socket).exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Some(Bus {
        daemon,
        address: format!("unix:path={}", socket.display()),
        _dir: dir,
    })
}

/// Stands in for the panel: remembers who registered.
struct Watcher(mpsc::UnboundedSender<String>);

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    fn register_status_notifier_item(&self, service: String) {
        let _ = self.0.send(service);
    }
}

async fn panel(bus: &Bus) -> (Connection, mpsc::UnboundedReceiver<String>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let connection = Builder::address(bus.address.as_str())
        .name("org.kde.StatusNotifierWatcher")
        .serve_at("/StatusNotifierWatcher", Watcher(tx))
        .build()
        .await
        .unwrap();
    (connection, rx)
}

async fn within<T>(what: &str, future: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), future)
        .await
        .unwrap_or_else(|_| panic!("timed out: {what}"))
}

async fn proxy<'a>(connection: &Connection, item: &str, path: &'a str, interface: &'a str) -> Proxy<'a> {
    zbus::proxy::Builder::new(connection)
        .destination(item.to_string())
        .path(path)
        .interface(interface)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .unwrap()
}

type ToolTip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);
type Properties = HashMap<String, OwnedVariant>;

fn label(properties: &Properties) -> Option<String> {
    properties
        .get("label")
        .and_then(|v| String::try_from(v.clone()).ok())
}

#[expect(clippy::too_many_lines, reason = "one scenario told from start to end")]
#[tokio::test]
async fn the_icon_follows_the_panel_and_the_status() {
    let Some(bus) = private_bus() else { return };
    let (status_tx, status_rx) = watch::channel(Status::default());
    let clicks = Arc::new(Mutex::new(vec![]));
    let seen = clicks.clone();
    let clicked: tray::Clicked = Arc::new(move |action, _| seen.lock().unwrap().push(action));
    let context = Context {
        server: "http://spielstand.home:8467".into(),
        version: "1.2.3".into(),
    };
    // The service starts before the panel: the icon waits, without an error
    let builder = Builder::address(bus.address.as_str());
    let running = tokio::spawn(tray::run(builder, status_rx, context, clicked));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!running.is_finished(), "the tray gave up without a panel");

    let (watcher, mut registered) = panel(&bus).await;
    let item = within("registration", registered.recv()).await.unwrap();
    assert!(item.starts_with("org.kde.StatusNotifierItem-"), "{item}");

    let client = Builder::address(bus.address.as_str()).build().await.unwrap();
    let icon = proxy(
        &client,
        &item,
        "/StatusNotifierItem",
        "org.kde.StatusNotifierItem",
    )
    .await;
    let pixmaps: Vec<(i32, i32, Vec<u8>)> = icon.get_property("IconPixmap").await.unwrap();
    assert!(
        pixmaps
            .iter()
            .any(|(w, h, data)| *w == 22 && *h == 22 && data.len() == 22 * 22 * 4)
    );
    assert_eq!(icon.get_property::<String>("Status").await.unwrap(), "Active");
    assert!(icon.get_property::<bool>("ItemIsMenu").await.unwrap());
    let tip: ToolTip = icon.get_property("ToolTip").await.unwrap();
    assert!(tip.3.starts_with("Offline"), "{}", tip.3);

    // A conflict draws attention until it is resolved
    let mut statuses = icon.receive_signal("NewStatus").await.unwrap();
    status_tx.send_modify(|s| {
        s.connected = true;
        s.conflicts.insert("Tom & Jerry".into());
    });
    let signal = within("NewStatus", statuses.next()).await.unwrap();
    assert_eq!(signal.body().deserialize::<String>().unwrap(), "NeedsAttention");
    let tip: ToolTip = icon.get_property("ToolTip").await.unwrap();
    assert!(
        tip.3.contains(pick(
            "Tom &amp; Jerry: auf zwei PCs gespielt",
            "Tom &amp; Jerry: played on two PCs"
        )),
        "{}",
        tip.3
    );

    // The menu: its layout decodes, and a click reaches the agent
    let menu = proxy(&client, &item, "/MenuBar", "com.canonical.dbusmenu").await;
    let (revision, (root, _, children)): (u32, (i32, Properties, Vec<OwnedVariant>)) = menu
        .call("GetLayout", &(0i32, -1i32, Vec::<String>::new()))
        .await
        .unwrap();
    assert!(revision > 1, "the conflict changed the menu");
    assert_eq!(root, 0);
    assert!(!children.is_empty());
    let entries: Vec<(i32, Properties)> = menu
        .call("GetGroupProperties", &(Vec::<i32>::new(), vec!["label"]))
        .await
        .unwrap();
    let id_of = |wanted: &str| {
        entries
            .iter()
            .find(|(_, p)| label(p).as_deref() == Some(wanted))
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("no {wanted} in {entries:?}"))
    };
    assert!(
        entries
            .iter()
            .any(|(_, p)| label(p).as_deref() == Some(pick("Konflikt: Tom & Jerry", "Conflict: Tom & Jerry")))
    );
    let () = menu
        .call(
            "Event",
            &(
                id_of(pick("Jetzt abgleichen", "Sync now")),
                "clicked",
                Variant::from(0i32),
                0u32,
            ),
        )
        .await
        .unwrap();
    assert_eq!(*clicks.lock().unwrap(), [Action::SyncNow]);

    // The panel restarts: the icon registers again
    watcher.close().await.unwrap();
    let (_watcher, mut registered) = panel(&bus).await;
    assert_eq!(
        within("registering again", registered.recv()).await.unwrap(),
        item
    );

    // The agent ends: so does the icon
    drop(status_tx);
    within("the tray to end", running).await.unwrap().unwrap();
}

#[tokio::test]
async fn without_a_bus_the_tray_ends_at_once() {
    let (_tx, status) = watch::channel(Status::default());
    let builder = Builder::address("unix:path=/nonexistent/spielstand-test-bus");
    let context = Context {
        server: "http://localhost".into(),
        version: "0".into(),
    };
    let ended = within(
        "the tray to give up",
        tray::run(builder, status, context, Arc::new(|_, _| {})),
    )
    .await;
    assert!(ended.is_err());
}
