//! A load that a crash or a power cut stops halfway, and who comes first afterwards: the launch
//! wrapper, the service, with or without the server, and with or without a session in between.

mod common;

use std::{collections::BTreeMap, sync::atomic::Ordering, time::Duration};

use common::{GAME, Pc, STAGED, Server, WRITTEN, pc, server, server_contents};
use spielstand_agent::{
    Mode, Outcome,
    daemon::{Timings, run_with},
    gate::{Refusal, refusal},
    journal,
    lang::pick,
    running,
};

type Slots = BTreeMap<String, String>;

fn slots(contents: &[(usize, &str)]) -> Slots {
    contents
        .iter()
        .map(|(n, text)| (format!("ER000{n}.sl2"), text.to_string()))
        .collect()
}

/// The saves without what the agent staged next to them.
fn saves(pc: &Pc) -> Slots {
    let mut all = pc.read_slots();
    all.retain(|name, _| !name.starts_with('.'));
    all
}

/// The head is two slots of another PC; `desktop` holds `before` and its load of the head died
/// at `look`. Returns the head.
async fn died(s: &Server, desktop: &Pc, before: &[(usize, &str)], look: usize) -> String {
    let deck = pc(s, "deck", false).await;
    for (n, text) in before {
        deck.write_slot(*n, text);
    }
    if !before.is_empty() {
        deck.agent.after_session(GAME, 60).await.unwrap();
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
        assert_eq!(saves(desktop), slots(before));
    }
    deck.write_slot(0, "new 0");
    deck.write_slot(1, "new 1");
    deck.agent.after_session(GAME, 60).await.unwrap();
    let died = desktop.cut_power_at(look);
    assert!(desktop.agent.sync_game(GAME, Mode::Background).await.is_err());
    assert!(died.load(Ordering::SeqCst));
    desktop.power_is_back();
    assert_eq!(journal::games(&desktop.agent.dirs), [GAME]);
    s.game(GAME).await["head"].as_str().unwrap().to_string()
}

const OLD: [(usize, &str); 2] = [(0, "old 0"), (1, "old 1")];

/// [`died`] with slot 0 new and slot 1 still old, its new file staged next to it.
async fn died_halfway(s: &Server, desktop: &Pc) -> String {
    let head = died(s, desktop, &OLD, WRITTEN).await;
    desktop.write_slot(1, "old 1");
    std::fs::write(
        desktop.save_file().with_file_name(".ER0001.sl2.spielstand-new"),
        "new 1",
    )
    .unwrap();
    head
}

fn nothing_left(pc: &Pc) {
    assert!(journal::games(&pc.agent.dirs).is_empty());
    assert_eq!(saves(pc), pc.read_slots(), "no staged file");
}

#[tokio::test]
async fn a_game_started_after_the_crash_gets_the_whole_new_state() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let head = died_halfway(&s, &desktop).await;
    let wrapper = desktop.other_process().await;
    let _game = running::lock(&wrapper.dirs, GAME).unwrap();
    assert_eq!(wrapper.prepare_launch(GAME).await, Outcome::Loaded(head));
    assert_eq!(saves(&desktop), slots(&[(0, "new 0"), (1, "new 1")]));
    nothing_left(&desktop);
    assert_eq!(s.version_count(GAME).await, 2, "the mixture is no version");
    assert!(desktop.ui.asked.lock().unwrap().is_empty(), "nor a question");
}

#[tokio::test]
async fn without_the_server_the_game_starts_with_the_whole_old_state() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let head = died_halfway(&s, &desktop).await;
    let wrapper = common::offline(&desktop.other_process().await);
    assert_eq!(wrapper.prepare_launch(GAME).await, Outcome::Offline);
    assert_eq!(saves(&desktop), slots(&OLD));
    nothing_left(&desktop);
    assert_eq!(wrapper.store.pending_count().await.unwrap(), 0);
    let loaded = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(loaded, Outcome::Loaded(head));
}

/// The game was played after the crash without any agent; what it saved then is the person's,
/// next to a slot the load brought and one it did not reach.
#[tokio::test]
async fn a_save_played_on_since_the_crash_stays_and_becomes_a_version() {
    for (slot, other) in [(0, (1, "old 1")), (1, (0, "new 0")), (2, (1, "old 1"))] {
        let s = server().await;
        let desktop = pc(&s, "desktop", false).await;
        died_halfway(&s, &desktop).await;
        desktop.write_slot(slot, "played since");
        let before = saves(&desktop);
        let wrapper = desktop.other_process().await;
        let outcome = wrapper.prepare_launch(GAME).await;
        assert!(matches!(outcome, Outcome::Conflict { .. }), "{slot}: {outcome:?}");
        assert_eq!(saves(&desktop), before, "{slot}");
        assert_eq!(before[&format!("ER000{}.sl2", other.0)], other.1);
        nothing_left(&desktop);
        let versions = server_contents(&s, GAME).await;
        assert!(versions.contains(&"played since".to_string()), "{slot}");
        let notices = desktop.ui.notices.lock().unwrap().clone();
        let interrupted = pick("Laden wurde unterbrochen", "loading was interrupted");
        assert!(notices.iter().any(|n| n.contains(interrupted)), "{notices:?}");
    }
}

/// Every file had arrived, only the note of it is missing: that is the new state, also for
/// what was played on it since.
#[tokio::test]
async fn a_load_that_got_through_counts() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let head = died(&s, &desktop, &OLD, WRITTEN).await;
    let wrapper = desktop.other_process().await;
    let away = common::offline(&wrapper);
    assert_eq!(away.prepare_launch(GAME).await, Outcome::Offline);
    assert_eq!(wrapper.store.base(GAME).await.unwrap().unwrap().version, head);
    nothing_left(&desktop);
    desktop.write_slot(0, "played on it");
    assert_eq!(wrapper.after_session(GAME, 60).await.unwrap(), Outcome::Uploaded);
    assert_eq!(s.game(GAME).await["conflict"], false);
}

#[tokio::test]
async fn a_load_that_had_not_begun_to_write_leaves_nothing() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    died(&s, &desktop, &OLD, STAGED).await;
    let staged = desktop.save_file().with_file_name(".ER0000.sl2.spielstand-new");
    std::fs::write(&staged, "ne").unwrap();
    desktop.offline().sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(saves(&desktop), slots(&OLD));
    nothing_left(&desktop);
}

/// The first state on a new PC: before it there was none, so none is left.
#[tokio::test]
async fn a_first_load_that_stopped_halfway_is_no_save_of_this_pc() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let head = died(&s, &desktop, &[], WRITTEN).await;
    std::fs::remove_file(desktop.slot_file(1)).unwrap();
    let wrapper = desktop.other_process().await;
    common::offline(&wrapper).prepare_launch(GAME).await;
    assert_eq!(saves(&desktop), slots(&[]));
    nothing_left(&desktop);
    assert_eq!(wrapper.prepare_launch(GAME).await, Outcome::Loaded(head));
    assert_eq!(s.version_count(GAME).await, 1);
}

/// While the game runs its files are left alone, and the mixture is not recorded as a state.
#[tokio::test]
async fn nothing_is_put_back_while_the_game_runs() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let head = died_halfway(&s, &desktop).await;
    let mixture = saves(&desktop);
    let game = running::lock(&desktop.agent.dirs, GAME).unwrap();
    assert_eq!(desktop.agent.observe(GAME).await.unwrap(), Outcome::GameRuns);
    let refused = desktop.agent.restore_version(GAME, &head).await.unwrap_err();
    assert_eq!(refusal(&refused), Some(Refusal::GameRuns));
    assert_eq!(saves(&desktop), mixture);
    assert_eq!(desktop.agent.store.pending_count().await.unwrap(), 0);
    drop(game);
    let loaded = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(loaded, Outcome::Loaded(head));
}

/// An older agent ran in between and recorded what it found: the note is about another disk.
#[tokio::test]
async fn a_note_from_before_the_base_moved_on_changes_nothing() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    died_halfway(&s, &desktop).await;
    let mixture = saves(&desktop);
    let base = spielstand_agent::store::Base {
        version: "later".into(),
        content_hash: "h".into(),
    };
    desktop.agent.store.set_base(GAME, &base).await.unwrap();
    desktop.offline().sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(saves(&desktop), mixture);
    nothing_left(&desktop);
}

/// The previous state's package is damaged and the server away: the game waits as it is, no
/// mixture becomes a version, and it goes on once the server is there.
#[tokio::test]
async fn what_cannot_be_put_back_yet_waits() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let head = died_halfway(&s, &desktop).await;
    for package in std::fs::read_dir(desktop.agent.dirs.cache()).unwrap() {
        std::fs::write(package.unwrap().path(), "damaged").unwrap();
    }
    let mixture = saves(&desktop);
    let away = desktop.offline();
    assert!(away.sync_game(GAME, Mode::Background).await.is_err());
    assert!(away.problem(GAME).is_some());
    assert_eq!(saves(&desktop), mixture);
    assert_eq!(away.store.pending_count().await.unwrap(), 0);
    let loaded = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(loaded, Outcome::Loaded(head));
    assert_eq!(desktop.agent.problem(GAME), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_service_settles_it_when_it_starts() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    // A first load: nothing else looks at a game this PC does not have yet.
    died(&s, &desktop, &[], WRITTEN).await;
    std::fs::remove_file(desktop.slot_file(1)).unwrap();
    // Looking through the whole disk, which would find it, is not due.
    std::fs::write(desktop.agent.dirs.last_full_scan(), "").unwrap();
    let hour = Duration::from_secs(3600);
    let timings = Timings {
        catch_up: hour,
        full_scan: hour,
        reconnect_min: hour,
        ..Timings::default()
    };
    let service = common::offline(&desktop.other_process().await);
    let service = tokio::spawn(run_with(service, timings));
    for _ in 0..400 {
        if journal::games(&desktop.agent.dirs).is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    service.abort();
    assert_eq!(saves(&desktop), slots(&[]));
    nothing_left(&desktop);
}

/// The person chose the head while this PC had an unsent state, and the load of it stopped before
/// the end: it stays what they chose, whichever way it is settled, when that state arrives.
#[tokio::test]
async fn a_version_loaded_by_hand_stays_chosen_after_a_crash() {
    for halfway in [false, true] {
        let s = server().await;
        let desktop = pc(&s, "desktop", false).await;
        for (n, text) in [(0, "one"), (1, "two")] {
            desktop.write_slot(n, text);
        }
        desktop.agent.after_session(GAME, 60).await.unwrap();
        let chosen = s.game(GAME).await["head"].as_str().unwrap().to_string();
        s.accept_uploads(&desktop, false);
        for (n, text) in [(0, "unsent"), (1, "unsent too")] {
            desktop.write_slot(n, text);
        }
        desktop.cut_power_at(WRITTEN);
        assert!(desktop.agent.restore_version(GAME, &chosen).await.is_err());
        desktop.power_is_back();
        if halfway {
            desktop.write_slot(1, "unsent too");
        }
        let service = desktop.other_process().await;
        common::offline(&service)
            .sync_game(GAME, Mode::Background)
            .await
            .unwrap();
        nothing_left(&desktop);

        s.accept_uploads(&desktop, true);
        assert_eq!(service.flush().await.unwrap().len(), 1);
        let game = s.game(GAME).await;
        assert_eq!(game["head"], chosen.as_str(), "halfway: {halfway}");
        assert_eq!(game["conflict"], false);
        service.sync_game(GAME, Mode::Background).await.unwrap();
        assert_eq!(saves(&desktop), slots(&[(0, "one"), (1, "two")]));
        assert_eq!(s.version_count(GAME).await, 2);
    }
}

/// The load got through, but the server never heard of it, took that version for unused and removed
/// it. This PC, which holds its saves, goes on all the same, and they are kept.
#[tokio::test]
async fn a_version_the_server_removed_meanwhile_holds_up_no_later_one() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let removed = died(&s, &desktop, &[], WRITTEN).await;
    let deck = pc(&s, "tablet", false).await;
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    deck.write_slot(0, "newer 0");
    deck.agent.after_session(GAME, 60).await.unwrap();
    let head = s.game(GAME).await["head"].as_str().unwrap().to_string();
    for sql in [
        "DELETE FROM device_bases WHERE version = ?",
        "UPDATE versions SET deleted_at = '2020-01-01T00:00:00Z' WHERE id = ?",
    ] {
        sqlx::query(sql)
            .bind(&removed)
            .execute(&s.state.db)
            .await
            .unwrap();
    }
    spielstand_server::gc::purge(&s.state).await.unwrap();
    assert!(!server_contents(&s, GAME).await.contains(&"new 0".to_string()));

    let service = desktop.other_process().await;
    let loaded = service.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(loaded, Outcome::Loaded(head.clone()));
    assert_eq!(saves(&desktop), slots(&[(0, "newer 0"), (1, "new 1")]));
    service.flush().await.unwrap();
    assert!(server_contents(&s, GAME).await.contains(&"new 0".to_string()));
    let game = s.game(GAME).await;
    assert_eq!(game["head"], head.as_str());
    assert_eq!(game["conflict"], false, "nobody is asked");
}

/// The saves are on a card, through a link, and it is out when the PC is on again: trying to load
/// the head there does not forget that the load before it is not settled.
#[cfg(unix)]
#[tokio::test]
async fn a_load_that_cannot_be_settled_yet_is_not_forgotten() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let folder = desktop.save_file().parent().unwrap().to_path_buf();
    let (card, away) = (desktop.home.join("card"), desktop.home.join("not inserted"));
    std::fs::create_dir_all(&card).unwrap();
    std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&card, &folder).unwrap();
    let head = died_halfway(&s, &desktop).await;
    std::fs::rename(&card, &away).unwrap();
    let _ = desktop.agent.sync_game(GAME, Mode::Background).await;
    std::fs::rename(&away, &card).unwrap();
    let outcome = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(outcome, Outcome::Loaded(head));
    assert_eq!(s.version_count(GAME).await, 2, "the mixture is no version");
    nothing_left(&desktop);
}

/// The one file in the folder of the loads under way.
fn record(pc: &Pc) -> std::path::PathBuf {
    let mut files = std::fs::read_dir(pc.agent.dirs.loads()).unwrap();
    files.next().unwrap().unwrap().path()
}

/// A drive that fails for a moment: the record is still what says that the disk holds a mixture.
#[tokio::test]
async fn a_record_that_cannot_be_read_now_is_not_forgotten() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    died_halfway(&s, &desktop).await;
    let versions = s.version_count(GAME).await;
    let record = record(&desktop);
    let text = std::fs::read(&record).unwrap();
    // A folder in its place cannot be read as a file.
    std::fs::remove_file(&record).unwrap();
    std::fs::create_dir(&record).unwrap();
    assert!(desktop.agent.sync_game(GAME, Mode::Background).await.is_err());
    assert!(record.exists());
    assert_eq!(s.version_count(GAME).await, versions, "the mixture is no version");
    assert!(desktop.agent.problem(GAME).is_some(), "it is said");

    std::fs::remove_dir(&record).unwrap();
    std::fs::write(&record, text).unwrap();
    desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(saves(&desktop), slots(&[(0, "new 0"), (1, "new 1")]));
    assert_eq!(s.version_count(GAME).await, versions);
    assert_eq!(desktop.agent.problem(GAME), None);
    nothing_left(&desktop);
}

#[tokio::test]
async fn a_record_that_makes_no_sense_is_put_aside() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    died(&s, &desktop, &OLD, STAGED).await;
    std::fs::write(record(&desktop), "{\"from\": \"a later version\"}").unwrap();
    desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    nothing_left(&desktop);
    let aside = std::fs::read_to_string(record(&desktop)).unwrap();
    assert!(aside.contains("a later version"));
}
