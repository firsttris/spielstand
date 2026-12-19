//! The menu, as `com.canonical.dbusmenu` (version 3) at `/MenuBar`: the panel asks for the
//! layout, draws it and reports clicks. Spec:
//! <https://github.com/AyatanaIndicators/libdbusmenu/blob/master/libdbusmenu-glib/dbus-menu.xml>.

use std::collections::HashMap;

use serde::Serialize;
use zbus::{Connection, OwnedVariant, Structure, Type, Variant, object_server::SignalEmitter};

use super::{
    Clicked, Shared,
    view::{Action, Entry},
};

pub const PATH: &str = "/MenuBar";

/// One property of a menu item, as the spec names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Property {
    Text(&'static str, String),
    Flag(&'static str, bool),
}

/// A menu entry with its id: the root is 0, the others follow in the order shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub properties: Vec<Property>,
    pub children: Vec<i32>,
    pub action: Option<Action>,
}

/// An underscore marks the access key in a dbusmenu label; a name's own is doubled.
fn label(text: &str) -> Property {
    Property::Text("label", text.replace('_', "__"))
}

fn properties(entry: &Entry) -> Vec<Property> {
    match entry {
        Entry::Item { label: text, action } => vec![label(text), Property::Flag("enabled", action.is_some())],
        Entry::Submenu { label: text, .. } => {
            vec![label(text), Property::Text("children-display", "submenu".into())]
        }
        Entry::Separator => vec![Property::Text("type", "separator".into())],
    }
}

fn add(nodes: &mut Vec<Node>, entries: &[Entry]) -> Vec<i32> {
    entries
        .iter()
        .map(|entry| {
            let id = nodes.len() as i32;
            nodes.push(Node {
                properties: properties(entry),
                children: vec![],
                action: match entry {
                    Entry::Item { action, .. } => action.clone(),
                    _ => None,
                },
            });
            if let Entry::Submenu { entries, .. } = entry {
                let children = add(nodes, entries);
                nodes[id as usize].children = children;
            }
            id
        })
        .collect()
}

/// The menu as nodes indexed by id.
pub fn flatten(entries: &[Entry]) -> Vec<Node> {
    let mut nodes = vec![Node {
        properties: vec![Property::Text("children-display", "submenu".into())],
        children: vec![],
        action: None,
    }];
    let top = add(&mut nodes, entries);
    nodes[0].children = top;
    nodes
}

type Properties = HashMap<String, OwnedVariant>;

fn encode(node: &Node, wanted: &[String]) -> Properties {
    node.properties
        .iter()
        .map(|p| match p {
            Property::Text(name, text) => (*name, Variant::from(text.as_str())),
            Property::Flag(name, flag) => (*name, Variant::from(*flag)),
        })
        .filter(|(name, _)| wanted.is_empty() || wanted.iter().any(|w| w == name))
        .filter_map(|(name, value)| Some((name.to_string(), value.try_to_owned().ok()?)))
        .collect()
}

/// `(ia{sv}av)`: an item, its properties and its children, each again a layout in a variant.
#[derive(Debug, Serialize, Type)]
pub struct Layout {
    id: i32,
    properties: Properties,
    children: Vec<OwnedVariant>,
}

fn layout(nodes: &[Node], id: i32, depth: i32, wanted: &[String]) -> Option<Layout> {
    let node = nodes.get(usize::try_from(id).ok()?)?;
    let children = if depth == 0 {
        vec![]
    } else {
        node.children
            .iter()
            .filter_map(|&child| layout(nodes, child, depth - 1, wanted))
            .filter_map(|child| {
                let structure = Structure::builder()
                    .add_field(child.id)
                    .add_field(child.properties)
                    .add_field(child.children)
                    .build()
                    .ok()?;
                Variant::from(structure).try_to_owned().ok()
            })
            .collect()
    };
    Some(Layout {
        id,
        properties: encode(node, wanted),
        children,
    })
}

pub struct Menu {
    pub shown: Shared,
    pub clicked: Clicked,
}

impl Menu {
    fn click(&self, connection: &Connection, id: i32, event: &str) -> bool {
        let action = {
            let shown = self.shown.read().unwrap();
            let Some(node) = usize::try_from(id).ok().and_then(|i| shown.menu.get(i)) else {
                return false;
            };
            node.action.clone()
        };
        if let (Some(action), "clicked") = (action, event) {
            (self.clicked)(action, connection.clone());
        }
        true
    }
}

fn unknown(id: i32) -> zbus::fdo::Error {
    zbus::fdo::Error::InvalidArgs(format!("no menu item {id}"))
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    async fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> zbus::fdo::Result<(u32, Layout)> {
        let shown = self.shown.read().unwrap();
        let tree = layout(&shown.menu, parent_id, recursion_depth, &property_names)
            .ok_or_else(|| unknown(parent_id))?;
        Ok((shown.revision, tree))
    }

    async fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, Properties)> {
        let shown = self.shown.read().unwrap();
        let ids = if ids.is_empty() {
            (0..shown.menu.len() as i32).collect()
        } else {
            ids
        };
        ids.into_iter()
            .filter_map(|id| {
                let node = shown.menu.get(usize::try_from(id).ok()?)?;
                Some((id, encode(node, &property_names)))
            })
            .collect()
    }

    async fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedVariant> {
        let shown = self.shown.read().unwrap();
        let node = usize::try_from(id)
            .ok()
            .and_then(|i| shown.menu.get(i))
            .ok_or_else(|| unknown(id))?;
        encode(node, std::slice::from_ref(&name))
            .remove(&name)
            .ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no property {name}")))
    }

    async fn event(
        &self,
        #[zbus(connection)] connection: &Connection,
        id: i32,
        event_id: String,
        _data: OwnedVariant,
        _timestamp: u32,
    ) -> zbus::fdo::Result<()> {
        self.click(connection, id, &event_id)
            .then_some(())
            .ok_or_else(|| unknown(id))
    }

    async fn event_group(
        &self,
        #[zbus(connection)] connection: &Connection,
        events: Vec<(i32, String, OwnedVariant, u32)>,
    ) -> Vec<i32> {
        events
            .into_iter()
            .filter(|(id, event, _, _)| !self.click(connection, *id, event))
            .map(|(id, ..)| id)
            .collect()
    }

    /// The menu is always up to date: it is rebuilt when the status changes.
    async fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    async fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (vec![], vec![])
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        vec![]
    }

    #[zbus(signal)]
    pub async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, action: Option<Action>) -> Entry {
        Entry::Item {
            label: label.into(),
            action,
        }
    }

    #[test]
    fn ids_follow_the_menu_depth_first_and_submenus_hold_their_children() {
        let nodes = flatten(&[
            item("Web-UI öffnen", Some(Action::OpenWebUi)),
            Entry::Submenu {
                label: "Zuletzt abgeglichen".into(),
                entries: vec![item("Hades", None), item("Celeste", None)],
            },
            Entry::Separator,
            item("Version", None),
        ]);
        assert_eq!(nodes[0].children, [1, 2, 5, 6]);
        assert_eq!(nodes[2].children, [3, 4]);
        assert_eq!(nodes[1].action, Some(Action::OpenWebUi));
        assert!(nodes[1].properties.contains(&Property::Flag("enabled", true)));
        assert!(nodes[6].properties.contains(&Property::Flag("enabled", false)));
        assert_eq!(nodes[5].properties, [Property::Text("type", "separator".into())]);
        assert!(
            nodes[2]
                .properties
                .contains(&Property::Text("children-display", "submenu".into()))
        );
    }

    #[test]
    fn underscores_in_names_are_not_access_keys() {
        let nodes = flatten(&[item("Konflikt: save_game", None)]);
        assert_eq!(
            nodes[1].properties[0],
            Property::Text("label", "Konflikt: save__game".into())
        );
    }

    #[test]
    fn the_layout_stops_at_the_depth_asked_for_and_only_carries_the_properties_asked_for() {
        let nodes = flatten(&[Entry::Submenu {
            label: "Liste".into(),
            entries: vec![item("Hades", None)],
        }]);
        let shallow = layout(&nodes, 0, 1, &[]).unwrap();
        assert_eq!(shallow.children.len(), 1);
        let only_labels = layout(&nodes, 1, -1, &["label".into()]).unwrap();
        assert_eq!(only_labels.properties.len(), 1);
        assert!(layout(&nodes, 0, 0, &[]).unwrap().children.is_empty());
        assert!(layout(&nodes, 9, -1, &[]).is_none());
    }
}
