//! What the tray shows for a [`Status`]: the icon, the tooltip and the menu. Pure, so every
//! state can be checked without a panel.

use spielstand_protocol::GameProblem;

use crate::{lang::pick, say, status::Status, text};

/// The icon's look, in the order of what matters most: a conflict before a problem before work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    Conflict,
    Problem,
    Working,
    Offline,
    Connected,
}

/// What a menu entry does when clicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    OpenWebUi,
    SyncNow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Item {
        label: String,
        /// `None`: shown, but not clickable.
        action: Option<Action>,
    },
    Submenu {
        label: String,
        entries: Vec<Entry>,
    },
    Separator,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub look: Look,
    /// Whether the panel should draw attention to the icon (`NeedsAttention`).
    pub attention: bool,
    pub title: String,
    /// Plain text, one line per fact.
    pub description: String,
    pub menu: Vec<Entry>,
}

/// What does not change while the agent runs.
#[derive(Clone, Debug)]
pub struct Context {
    pub server: String,
    pub version: String,
}

pub fn look(status: &Status) -> Look {
    if !status.conflicts.is_empty() {
        Look::Conflict
    } else if !status.problems.is_empty() {
        Look::Problem
    } else if !status.working.is_empty() {
        Look::Working
    } else if !status.connected {
        Look::Offline
    } else {
        Look::Connected
    }
}

fn versions(count: usize) -> String {
    match count {
        1 => pick("1 Version", "1 version").into(),
        n => say!("{n} Versionen", "{n} versions"),
    }
}

fn waiting(status: &Status) -> usize {
    status.outbox.values().sum()
}

fn working_line(status: &Status) -> Option<String> {
    use crate::status::Work;
    let (uploads, loads): (Vec<&Work>, Vec<&Work>) =
        status.working.keys().partition(|w| matches!(w, Work::Upload(_)));
    let names = |works: &[&Work]| {
        works
            .iter()
            .map(|w| match w {
                Work::Upload(g) | Work::Load(g) => g.as_str(),
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    match (uploads.is_empty(), loads.is_empty()) {
        (true, true) => None,
        (false, true) => Some(say!("Lädt hoch: {}", "Uploading: {}", names(&uploads))),
        (true, false) => Some(say!("Lädt: {}", "Loading: {}", names(&loads))),
        (false, false) => Some(say!(
            "Lädt hoch: {}; lädt: {}",
            "Uploading: {}; loading: {}",
            names(&uploads),
            names(&loads)
        )),
    }
}

fn description(status: &Status, context: &Context) -> String {
    let connection = if status.connected {
        say!("Verbunden mit {}", "Connected to {}", context.server)
    } else {
        say!(
            "Offline, {} nicht erreichbar",
            "Offline, {} is not reachable",
            context.server
        )
    };
    let conflicts = status.conflicts.iter().map(|g| {
        say!(
            "{g}: auf zwei PCs gespielt, in der Web-UI wählen",
            "{g}: played on two PCs, choose in the web UI"
        )
    });
    let problems = status
        .problems
        .iter()
        .map(|(g, p)| format!("{g}: {}", text::problem(p)));
    let outbox = (waiting(status) > 0).then(|| {
        say!(
            "{} warten auf den Upload",
            "{} waiting for the upload",
            versions(waiting(status))
        )
    });
    std::iter::once(connection)
        .chain(conflicts)
        .chain(problems)
        .chain(working_line(status))
        .chain(outbox)
        .collect::<Vec<_>>()
        .join("\n")
}

fn item(label: impl Into<String>, action: Option<Action>) -> Entry {
    Entry::Item {
        label: label.into(),
        action,
    }
}

/// Conflicts and problems, each opening the web UI, where they are resolved.
fn attention_entries(status: &Status) -> Vec<Entry> {
    let conflicts = status
        .conflicts
        .iter()
        .map(|g| item(say!("Konflikt: {g}", "Conflict: {g}"), Some(Action::OpenWebUi)));
    let problems = status.problems.iter().map(|(g, p)| {
        let short = match p {
            GameProblem::Failed { .. } => pick("Laden fehlgeschlagen", "loading failed").to_string(),
            GameProblem::BackupFailed { .. } => {
                pick("Sichern fehlgeschlagen", "backing up failed").to_string()
            }
            GameProblem::PlaceMissing { .. } => {
                pick("Ort der Spielstände fehlt", "place of the saves missing").to_string()
            }
            GameProblem::SeveralPlaces { .. } => {
                pick("Spielstand an mehreren Orten", "save in several places").to_string()
            }
            other => text::problem(other),
        };
        item(format!("Problem: {g} ({short})"), Some(Action::OpenWebUi))
    });
    conflicts.chain(problems).collect()
}

fn recent_entry(status: &Status) -> Option<Entry> {
    (!status.recent.is_empty()).then(|| Entry::Submenu {
        label: pick("Zuletzt abgeglichen", "Synced lately").into(),
        entries: status
            .recent
            .iter()
            .map(|(game, at)| {
                item(
                    format!("{game} – {}", at.format(pick("%d.%m. %H:%M", "%b %d, %H:%M"))),
                    None,
                )
            })
            .collect(),
    })
}

fn outbox_entry(status: &Status) -> Option<Entry> {
    (waiting(status) > 0).then(|| Entry::Submenu {
        label: say!(
            "Warten auf Upload: {}",
            "Waiting for upload: {}",
            versions(waiting(status))
        ),
        entries: status
            .outbox
            .iter()
            .map(|(game, count)| item(format!("{game} ({count})"), None))
            .collect(),
    })
}

fn menu(status: &Status, context: &Context) -> Vec<Entry> {
    let attention = attention_entries(status);
    let lists: Vec<Entry> = recent_entry(status)
        .into_iter()
        .chain(outbox_entry(status))
        .collect();
    let mut entries = vec![
        item(pick("Web-UI öffnen", "Open web UI"), Some(Action::OpenWebUi)),
        // Offline a sync only records the disk; the catch-up does that on its own.
        item(
            pick("Jetzt abgleichen", "Sync now"),
            status.connected.then_some(Action::SyncNow),
        ),
    ];
    for section in [attention, lists] {
        if !section.is_empty() {
            entries.push(Entry::Separator);
            entries.extend(section);
        }
    }
    entries.push(Entry::Separator);
    entries.push(item(
        say!("Spielstand-Agent {}", "Spielstand agent {}", context.version),
        None,
    ));
    entries
}

pub fn view(status: &Status, context: &Context) -> View {
    let look = look(status);
    View {
        look,
        attention: matches!(look, Look::Conflict | Look::Problem),
        title: "Spielstand".into(),
        description: description(status, context),
        menu: menu(status, context),
    }
}

#[cfg(test)]
mod tests;
