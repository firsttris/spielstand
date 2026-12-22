//! What the tray shows for a [`Status`]: the icon, the tooltip and the menu. Pure, so every
//! state can be checked without a panel.

use spielstand_protocol::GameProblem;

use crate::{status::Status, text};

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

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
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
        (false, true) => Some(format!("Lädt hoch: {}", names(&uploads))),
        (true, false) => Some(format!("Lädt: {}", names(&loads))),
        (false, false) => Some(format!("Lädt hoch: {}; lädt: {}", names(&uploads), names(&loads))),
    }
}

fn description(status: &Status, context: &Context) -> String {
    let connection = if status.connected {
        format!("Verbunden mit {}", context.server)
    } else {
        format!("Offline, {} nicht erreichbar", context.server)
    };
    let conflicts = status
        .conflicts
        .iter()
        .map(|g| format!("{g}: auf zwei PCs gespielt, in der Web-UI wählen"));
    let problems = status
        .problems
        .iter()
        .map(|(g, p)| format!("{g}: {}", text::problem(p)));
    let outbox = (waiting(status) > 0).then(|| {
        format!(
            "{} warten auf den Upload",
            plural(waiting(status), "Version", "Versionen")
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
        .map(|g| item(format!("Konflikt: {g}"), Some(Action::OpenWebUi)));
    let problems = status.problems.iter().map(|(g, p)| {
        let short = match p {
            GameProblem::Failed { .. } => "Laden fehlgeschlagen".to_string(),
            GameProblem::BackupFailed { .. } => "Sichern fehlgeschlagen".to_string(),
            GameProblem::PlaceMissing { .. } => "Ort der Spielstände fehlt".to_string(),
            GameProblem::SeveralPlaces { .. } => "Spielstand an mehreren Orten".to_string(),
            other => text::problem(other),
        };
        item(format!("Problem: {g} ({short})"), Some(Action::OpenWebUi))
    });
    conflicts.chain(problems).collect()
}

fn recent_entry(status: &Status) -> Option<Entry> {
    (!status.recent.is_empty()).then(|| Entry::Submenu {
        label: "Zuletzt abgeglichen".into(),
        entries: status
            .recent
            .iter()
            .map(|(game, at)| item(format!("{game} – {}", at.format("%d.%m. %H:%M")), None))
            .collect(),
    })
}

fn outbox_entry(status: &Status) -> Option<Entry> {
    (waiting(status) > 0).then(|| Entry::Submenu {
        label: format!(
            "Warten auf Upload: {}",
            plural(waiting(status), "Version", "Versionen")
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
        item("Web-UI öffnen", Some(Action::OpenWebUi)),
        // Offline a sync only records the disk; the catch-up does that on its own.
        item("Jetzt abgleichen", status.connected.then_some(Action::SyncNow)),
    ];
    for section in [attention, lists] {
        if !section.is_empty() {
            entries.push(Entry::Separator);
            entries.extend(section);
        }
    }
    entries.push(Entry::Separator);
    entries.push(item(format!("Spielstand-Agent {}", context.version), None));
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
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::status::Work;

    fn context() -> Context {
        Context {
            server: "http://spielstand.home:8467".into(),
            version: "1.2.3".into(),
        }
    }

    fn connected() -> Status {
        Status {
            connected: true,
            ..Status::default()
        }
    }

    fn labels(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .map(|e| match e {
                Entry::Item { label, .. } | Entry::Submenu { label, .. } => label.clone(),
                Entry::Separator => "---".into(),
            })
            .collect()
    }

    #[test]
    fn connected_and_idle_is_quiet() {
        let shown = view(&connected(), &context());
        assert_eq!(shown.look, Look::Connected);
        assert!(!shown.attention);
        assert_eq!(shown.description, "Verbunden mit http://spielstand.home:8467");
        assert_eq!(
            labels(&shown.menu),
            [
                "Web-UI öffnen",
                "Jetzt abgleichen",
                "---",
                "Spielstand-Agent 1.2.3"
            ]
        );
        assert_eq!(shown.menu[1], item("Jetzt abgleichen", Some(Action::SyncNow)));
    }

    #[test]
    fn offline_cannot_sync_now_and_says_what_waits() {
        let mut status = Status::default();
        status.outbox.insert("Hades".into(), 2);
        status.outbox.insert("Celeste".into(), 1);
        let shown = view(&status, &context());
        assert_eq!(shown.look, Look::Offline);
        assert_eq!(shown.menu[1], item("Jetzt abgleichen", None));
        assert_eq!(
            shown.description,
            "Offline, http://spielstand.home:8467 nicht erreichbar\n3 Versionen warten auf den Upload"
        );
        let Some(Entry::Submenu { label, entries }) =
            shown.menu.iter().find(|e| matches!(e, Entry::Submenu { .. }))
        else {
            panic!("no outbox submenu: {:?}", shown.menu);
        };
        assert_eq!(label, "Warten auf Upload: 3 Versionen");
        assert_eq!(labels(entries), ["Celeste (1)", "Hades (2)"]);
    }

    #[test]
    fn work_shows_what_moves() {
        let mut status = connected();
        status.working.insert(Work::Upload("Hades".into()), 1);
        status.working.insert(Work::Load("Celeste".into()), 1);
        let shown = view(&status, &context());
        assert_eq!(shown.look, Look::Working);
        assert!(!shown.attention);
        assert!(shown.description.ends_with("Lädt hoch: Hades; lädt: Celeste"));
    }

    #[test]
    fn a_conflict_outranks_everything_and_stays_in_the_menu() {
        let mut status = Status::default();
        status.working.insert(Work::Upload("Hades".into()), 1);
        status.problems.insert("Celeste".into(), GameProblem::NoPrefix);
        status.conflicts.insert("Hades".into());
        let shown = view(&status, &context());
        assert_eq!(shown.look, Look::Conflict);
        assert!(shown.attention);
        assert!(
            shown
                .menu
                .contains(&item("Konflikt: Hades", Some(Action::OpenWebUi)))
        );
        assert!(shown.description.contains("Hades: auf zwei PCs gespielt"));
        assert!(shown.description.contains("Celeste: kein Wine-Prefix"));
    }

    #[test]
    fn a_problem_needs_attention_and_keeps_its_menu_entry_short() {
        let mut status = connected();
        status.problems.insert(
            "Hades".into(),
            GameProblem::Failed {
                message: "a very long error from deep down".into(),
            },
        );
        let shown = view(&status, &context());
        assert_eq!(shown.look, Look::Problem);
        assert!(shown.attention);
        assert!(shown.menu.contains(&item(
            "Problem: Hades (Laden fehlgeschlagen)",
            Some(Action::OpenWebUi)
        )));
        assert!(shown.description.contains("a very long error from deep down"));
    }

    #[test]
    fn the_games_synced_lately_are_listed_with_their_time() {
        let mut status = connected();
        let at = NaiveDate::from_ymd_opt(2026, 12, 18)
            .unwrap()
            .and_hms_opt(14, 32, 0)
            .unwrap();
        status.recent.push(("Hades".into(), at));
        let shown = view(&status, &context());
        assert_eq!(
            labels(&shown.menu),
            [
                "Web-UI öffnen",
                "Jetzt abgleichen",
                "---",
                "Zuletzt abgeglichen",
                "---",
                "Spielstand-Agent 1.2.3"
            ]
        );
        let Entry::Submenu { entries, .. } = &shown.menu[3] else {
            panic!()
        };
        assert_eq!(entries, &[item("Hades – 18.12. 14:32", None)]);
    }
}
