//! The icon itself, as `org.kde.StatusNotifierItem` at `/StatusNotifierItem`: the panel reads
//! these properties and reads them again when a `New…` signal says they changed. Spec:
//! <https://www.freedesktop.org/wiki/Specifications/StatusNotifierItem/StatusNotifierItem/>.
//!
//! There is no `Activate` method on purpose: the item is a menu (`ItemIsMenu`), and GNOME's
//! AppIndicator extension waits out a double click on every click when `Activate` exists, while
//! Plasma before 6.4 calls it and opens the menu only when it is unknown (as ksni does it,
//! `src/dbus_interface.rs`, `MenuOnlyStatusNotifierItem`).

use zbus::{OwnedObjectPath, object_server::SignalEmitter};

use super::{Shared, icon, menu, view::View};

pub const PATH: &str = "/StatusNotifierItem";

/// The tooltip as `(sa(iiay)ss)`: icon name, icon pixmaps, title, description.
type ToolTip = (String, Vec<icon::Pixmap>, String, String);

/// Plasma reads the description as rich text: names are escaped, lines are breaks.
pub fn markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\n', "<br/>")
}

pub fn status(view: &View) -> &'static str {
    if view.attention {
        "NeedsAttention"
    } else {
        "Active"
    }
}

pub struct Item {
    pub shown: Shared,
}

impl Item {
    fn view<T>(&self, read: impl FnOnce(&View) -> T) -> T {
        read(&self.shown.read().unwrap().view)
    }
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "spielstand-agent"
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.view(|v| v.title.clone())
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        self.view(status)
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn menu(&self) -> OwnedObjectPath {
        OwnedObjectPath::try_from(menu::PATH).expect("a valid object path")
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        true
    }

    /// Empty: the pixmaps are the icon, there is no themed one.
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<icon::Pixmap> {
        self.view(|v| icon::pixmaps(v.look))
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<icon::Pixmap> {
        vec![]
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &str {
        ""
    }

    /// The same picture: it already says what needs attention.
    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<icon::Pixmap> {
        self.view(|v| icon::pixmaps(v.look))
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        self.view(|v| (String::new(), vec![], v.title.clone(), markup(&v.description)))
    }

    /// The panel draws the menu itself.
    fn context_menu(&self, _x: i32, _y: i32) -> zbus::fdo::Result<()> {
        Err(zbus::fdo::Error::UnknownMethod("the menu is at Menu".into()))
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    pub async fn new_title(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_inject_markup_and_lines_become_breaks() {
        assert_eq!(
            markup("Tom & Jerry <Deluxe>\nOffline"),
            "Tom &amp; Jerry &lt;Deluxe&gt;<br/>Offline"
        );
    }
}
