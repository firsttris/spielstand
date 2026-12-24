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
fn an_english_session_gets_an_english_menu() {
    let mut status = connected();
    status.conflicts.insert("Hades".into());
    let shown = crate::lang::in_english(|| view(&status, &context()));
    assert_eq!(
        labels(&shown.menu),
        [
            "Open web UI",
            "Sync now",
            "---",
            "Conflict: Hades",
            "---",
            "Spielstand agent 1.2.3"
        ]
    );
    assert!(shown.description.contains("Hades: played on two PCs"));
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
