//! The server was lost after it confirmed a state and before it copied it to the mirror. The PC
//! that has the state is the only one that knows it: nothing is loaded over it unasked.
//!
//! For Linux only.

#![cfg(unix)]

mod common;

use std::path::Path;

use common::*;
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_agent::{Agent, Choice, Mode, Outcome, client::Client};
use spielstand_core::retention::Policy;
use spielstand_protocol::{PairRequest, PreviousPairing, paths};
use spielstand_server::{
    gc,
    mirror::{self, Remote},
};

struct Mirror {
    dir: tempfile::TempDir,
    remote: Box<dyn Remote>,
}

impl Mirror {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let remote = mirror::remote(&dir.path().to_string_lossy(), "rclone");
        Self { dir, remote }
    }

    async fn copy(&self, s: &Server) {
        mirror::sync_once(&s.state, self.remote.as_ref()).await.unwrap();
    }

    async fn rebuild(&self) -> Server {
        let fresh = server().await;
        // An error only names what is missing; everything else was restored.
        let _ = mirror::restore(&fresh.state, self.remote.as_ref()).await;
        fresh
    }
}

/// The agent of `pc` after the PC paired with `s` again.
async fn paired_again(s: &Server, pc: &Pc) -> Agent {
    let res = s.admin(Method::POST, "/api/pair-codes").send().await.unwrap();
    let code: Value = res.json().await.unwrap();
    let old = &pc.agent.config;
    let request = PairRequest {
        code: code["code"].as_str().unwrap().into(),
        name: old.name.clone(),
        hostname: old.name.clone(),
        os: "test".into(),
        agent_version: "test".into(),
        previous: Some(PreviousPairing {
            device_id: old.device_id.clone(),
            token: old.token.clone(),
            keep_name: true,
        }),
    };
    let paired = Client::pair(&s.url, &request).await.unwrap();
    let mut config = old.clone();
    (config.server, config.token) = (s.url.clone(), paired.token.clone());
    (config.device_id) = paired.device_id;
    Agent::new(
        pc.agent.dirs.clone(),
        config,
        pc.agent.store.clone(),
        Client::new(&s.url, &paired.token),
        pc.agent.scanner.clone(),
        pc.ui.clone(),
        pc.agent.sources.clone(),
    )
}

async fn sync(agent: &Agent, mode: Mode) -> Outcome {
    agent.sync_game(GAME, mode).await.unwrap()
}

/// The lost server (the PC's disk is in its folder), a PC with the state "newest", and the server rebuilt from a mirror that ends with "old".
async fn rebuilt() -> (Server, Server, Pc, Agent) {
    let (lost, m) = (server().await, Mirror::new());
    let pc = pc(&lost, "desktop", false).await;
    pc.write_save("old");
    sync(&pc.agent, Mode::Background).await;
    m.copy(&lost).await;
    pc.write_save("newest");
    sync(&pc.agent, Mode::Background).await;
    let fresh = m.rebuild().await;
    let agent = paired_again(&fresh, &pc).await;
    (lost, fresh, pc, agent)
}

#[tokio::test]
async fn a_state_that_was_not_mirrored_stays_on_the_pc_and_is_offered() {
    let (_lost, s, pc, agent) = rebuilt().await;
    let outcome = sync(&agent, Mode::Background).await;
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    assert_eq!(pc.read_save().as_deref(), Some("newest"));
    assert!(server_contents(&s, GAME).await.contains(&"newest".to_string()));
    let detail = s.game(GAME).await;
    assert_eq!(detail["conflict"], true, "{detail}");

    let again = sync(&agent, Mode::Background).await;
    assert!(
        matches!(again, Outcome::Conflict { .. }),
        "asked once, kept once: {again:?}"
    );
    assert_eq!(s.game(GAME).await["versions"], detail["versions"]);
}

#[tokio::test]
async fn the_choice_at_the_start_of_the_game_counts() {
    for (choice, stays) in [(Choice::Mine, "newest"), (Choice::Theirs, "old")] {
        let (_lost, s, pc, agent) = rebuilt().await;
        pc.ui.answers.lock().unwrap().push_back(choice);
        agent.prepare_launch(GAME).await;
        assert_eq!(pc.read_save().as_deref(), Some(stays));
        assert_eq!(s.game(GAME).await["conflict"], false);
        assert!(server_contents(&s, GAME).await.contains(&"newest".to_string()));
    }
}

/// Nothing would be loaded here, but the server would not have the state either.
#[tokio::test]
async fn a_game_that_is_only_backed_up_is_backed_up_again() {
    let (_lost, s, pc, agent) = rebuilt().await;
    agent.settings.write().unwrap().default_mode = spielstand_protocol::SaveMode::Backup;
    sync(&agent, Mode::Background).await;
    assert_eq!(pc.read_save().as_deref(), Some("newest"));
    assert!(server_contents(&s, GAME).await.contains(&"newest".to_string()));
}

#[tokio::test]
async fn a_game_the_mirror_did_not_have_at_all_is_uploaded_again() {
    let (lost, m) = (server().await, Mirror::new());
    let pc = pc(&lost, "desktop", false).await;
    m.copy(&lost).await;
    pc.write_save("first");
    sync(&pc.agent, Mode::Background).await;
    // A mirror without versions cannot be restored: the new server starts empty.
    let fresh = server().await;
    let agent = paired_again(&fresh, &pc).await;
    assert_eq!(sync(&agent, Mode::Background).await, Outcome::Uploaded);
    assert_eq!(server_contents(&fresh, GAME).await, ["first"]);
}

/// Asked again every time: what the server had yesterday it may have lost since.
#[tokio::test]
async fn a_state_the_server_once_had_is_backed_up_again_too() {
    let s = server().await;
    let (pc, other) = (
        pc(&s, "desktop", false).await,
        common::pc(&s, "deck", false).await,
    );
    s.set_mode(GAME, Some("backup"), &[&pc, &other]).await;
    pc.write_save("newest");
    sync(&pc.agent, Mode::Background).await;
    other.write_save("theirs");
    sync(&other.agent, Mode::Background).await;
    let newest = pc.agent.store.base(GAME).await.unwrap().unwrap().version;
    let theirs = other.agent.store.base(GAME).await.unwrap().unwrap().version;
    for query in [
        "DELETE FROM device_bases WHERE ?1 != ''",
        "DELETE FROM conflicts WHERE ?1 != ''",
        "UPDATE games SET head = ?1",
    ] {
        sqlx::query(query)
            .bind(&theirs)
            .execute(&s.state.db)
            .await
            .unwrap();
    }
    assert_eq!(sync(&pc.agent, Mode::Background).await, Outcome::UpToDate);
    sqlx::query("DELETE FROM versions WHERE id = ?")
        .bind(&newest)
        .execute(&s.state.db)
        .await
        .unwrap();
    sync(&pc.agent, Mode::Background).await;
    assert!(server_contents(&s, GAME).await.contains(&"newest".to_string()));
}

/// The server's data was put back under a running agent: the token still counts.
#[tokio::test]
async fn an_agent_that_goes_on_running_notices_it_too() {
    let s = server().await;
    let pc = pc(&s, "desktop", false).await;
    pc.write_save("old");
    sync(&pc.agent, Mode::Background).await;
    let old = s.game(GAME).await["head"].clone();
    pc.write_save("newest");
    sync(&pc.agent, Mode::Background).await;
    let db = &s.state.db;
    for query in [
        "DELETE FROM device_bases",
        "UPDATE games SET head = ?1",
        "DELETE FROM versions WHERE id != ?1",
    ] {
        sqlx::query(query).bind(old.as_str()).execute(db).await.unwrap();
    }
    let outcome = sync(&pc.agent, Mode::Background).await;
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    assert_eq!(pc.read_save().as_deref(), Some("newest"));
}

/// The power went during a load, the server lost what the PC had, and the power went again before
/// the PC had asked it anything. The state is safe as soon as the PC reaches the server.
#[tokio::test]
async fn a_lost_state_survives_two_power_cuts_in_a_row() {
    let s = server().await;
    let (desktop, deck) = (pc(&s, "desktop", false).await, pc(&s, "deck", false).await);
    desktop.write_save("old");
    sync(&desktop.agent, Mode::Background).await;
    let old = s.game(GAME).await["head"].clone();
    desktop.write_save("newest");
    sync(&desktop.agent, Mode::Background).await;
    sync(&deck.agent, Mode::Background).await;
    deck.write_save("from the deck");
    sync(&deck.agent, Mode::Background).await;

    let power_cut = async || {
        let died = desktop.cut_power_at(STAGED);
        assert!(desktop.agent.sync_game(GAME, Mode::Background).await.is_err());
        assert!(died.load(std::sync::atomic::Ordering::SeqCst));
        desktop.power_is_back();
    };
    power_cut().await;
    for query in [
        "DELETE FROM device_bases",
        "UPDATE games SET head = ?1",
        "DELETE FROM versions WHERE id != ?1",
    ] {
        sqlx::query(query)
            .bind(old.as_str())
            .execute(&s.state.db)
            .await
            .unwrap();
    }
    power_cut().await;
    assert_eq!(server_contents(&s, GAME).await, ["old"], "nothing was asked yet");

    let outcome = sync(&desktop.agent, Mode::Background).await;
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    assert_eq!(desktop.read_save().as_deref(), Some("newest"));
    assert!(server_contents(&s, GAME).await.contains(&"newest".to_string()));
}

#[tokio::test]
async fn the_server_tells_a_removed_version_from_one_it_never_had() {
    let s = server().await;
    let pc = pc(&s, "desktop", false).await;
    sqlx::query("INSERT INTO removed_versions (id, game) VALUES ('removed', ?)")
        .bind(GAME)
        .execute(&s.state.db)
        .await
        .unwrap();
    let code = async |id: &str| {
        let res = reqwest::Client::new()
            .get(format!(
                "{}{}/{id}/meta",
                s.url,
                spielstand_protocol::paths::VERSIONS
            ))
            .bearer_auth(&pc.agent.config.token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 404, "what older agents go by");
        res.json::<Value>().await.unwrap()["code"].clone()
    };
    assert_eq!(code("removed").await, json!("notFound"));
    assert_eq!(code("never").await, json!("versionNeverKnown"));
}

/// Two PCs in step hold the lost state. Neither is rolled back before the person chose.
#[tokio::test]
async fn a_lost_state_on_two_pcs_is_replaced_on_neither() {
    let (lost, m) = (server().await, Mirror::new());
    let (a, b) = (pc(&lost, "desktop", false).await, pc(&lost, "deck", false).await);
    a.write_save("old");
    sync(&a.agent, Mode::Background).await;
    sync(&b.agent, Mode::Background).await;
    m.copy(&lost).await;
    a.write_save("newest");
    sync(&a.agent, Mode::Background).await;
    assert!(matches!(
        sync(&b.agent, Mode::Background).await,
        Outcome::Loaded(_)
    ));
    let s = m.rebuild().await;
    let (agent_a, agent_b) = (paired_again(&s, &a).await, paired_again(&s, &b).await);
    let mut said = vec![];
    for _ in 0..2 {
        said.push(("desktop", sync(&agent_a, Mode::Background).await));
        said.push(("deck", sync(&agent_b, Mode::Background).await));
    }
    assert_eq!(s.game(GAME).await["conflict"], true, "nobody chose yet");
    assert_eq!(a.read_save().as_deref(), Some("newest"));
    assert_eq!(b.read_save().as_deref(), Some("newest"), "{said:?}");

    // Playing on is no choice; choosing is.
    a.write_save("newer still");
    sync(&agent_a, Mode::Background).await;
    let outcome = sync(&agent_b, Mode::Background).await;
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
    agent_a.answer_conflict(GAME, Choice::Mine).await.unwrap();
    sync(&agent_b, Mode::Background).await;
    assert_eq!(b.read_save().as_deref(), Some("newer still"));
}

/// The other PC comes back only after the first one played on from the lost state.
#[tokio::test]
async fn a_pc_that_comes_later_keeps_the_lost_state_too() {
    let (lost, m) = (server().await, Mirror::new());
    let (a, b) = (pc(&lost, "desktop", false).await, pc(&lost, "deck", false).await);
    a.write_save("old");
    sync(&a.agent, Mode::Background).await;
    m.copy(&lost).await;
    a.write_save("newest");
    sync(&a.agent, Mode::Background).await;
    sync(&b.agent, Mode::Background).await;
    assert_eq!(b.read_save().as_deref(), Some("newest"));
    let s = m.rebuild().await;
    let agent_a = paired_again(&s, &a).await;
    sync(&agent_a, Mode::Background).await;
    a.write_save("newer still");
    sync(&agent_a, Mode::Background).await;

    let agent_b = paired_again(&s, &b).await;
    for _ in 0..2 {
        let outcome = sync(&agent_b, Mode::Background).await;
        assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");
        assert_eq!(b.read_save().as_deref(), Some("newest"));
    }
}

/// Both PCs made the lost state a version again before either heard of the other's.
#[tokio::test]
async fn the_same_lost_state_from_two_pcs_is_replaced_on_neither() {
    let (lost, m) = (server().await, Mirror::new());
    let (a, mut b) = (pc(&lost, "desktop", false).await, pc(&lost, "deck", false).await);
    a.write_save("old");
    sync(&a.agent, Mode::Background).await;
    m.copy(&lost).await;
    a.write_save("newest");
    sync(&a.agent, Mode::Background).await;
    sync(&b.agent, Mode::Background).await;
    let s = m.rebuild().await;
    let agent_a = paired_again(&s, &a).await;
    b.agent = paired_again(&s, &b).await;
    // Recorded, but not sent: the server could not say what it knows.
    s.accept(paths::KNOWN, &b, false);
    assert_eq!(sync(&b.agent, Mode::Background).await, Outcome::Offline);
    s.accept(paths::KNOWN, &b, true);
    sync(&agent_a, Mode::Background).await;

    for _ in 0..2 {
        let outcome = sync(&b.agent, Mode::Background).await;
        assert_eq!(b.read_save().as_deref(), Some("newest"), "{outcome:?}");
    }
    assert_eq!(s.game(GAME).await["conflict"], true);
}

/// Only one older version is missing in the mirror (its files were damaged); the current state,
/// which grew from it, is there. A PC that still has the older one is behind, not apart.
#[tokio::test]
async fn a_pc_behind_follows_the_head_that_grew_from_its_missing_version() {
    let (lost, m) = (server().await, Mirror::new());
    let (a, b) = (pc(&lost, "desktop", false).await, pc(&lost, "deck", false).await);
    a.write_save("one");
    sync(&a.agent, Mode::Background).await;
    sync(&b.agent, Mode::Background).await;
    let one = lost.game(GAME).await["head"].as_str().unwrap().to_string();
    a.write_save("two");
    sync(&a.agent, Mode::Background).await;
    m.copy(&lost).await;
    let mut removed = 0;
    remove_files_of(m.dir.path(), &one, &mut removed);
    assert_eq!(removed, 2, "package and record");
    let s = m.rebuild().await;
    let agent_b = paired_again(&s, &b).await;
    let outcome = sync(&agent_b, Mode::Background).await;
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(b.read_save().as_deref(), Some("two"));
    assert_eq!(s.game(GAME).await["conflict"], false);
}

fn remove_files_of(dir: &Path, id: &str, removed: &mut usize) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            remove_files_of(&path, id, removed);
        } else if path.file_name().unwrap().to_string_lossy().starts_with(id) {
            std::fs::remove_file(&path).unwrap();
            *removed += 1;
        }
    }
}

/// The mirror did not have the game, and it was played while there was no server.
#[tokio::test]
async fn a_game_the_mirror_did_not_have_gets_a_current_state_also_when_played_meanwhile() {
    let lost = server().await;
    let pc = pc(&lost, "desktop", false).await;
    pc.write_save("first");
    sync(&pc.agent, Mode::Background).await;
    pc.write_save("second");
    let fresh = server().await;
    let agent = paired_again(&fresh, &pc).await;
    let outcome = sync(&agent, Mode::Background).await;
    let detail = fresh.game(GAME).await;
    assert_eq!(
        server_contents(&fresh, GAME).await,
        ["second", "first"],
        "what it was played on is kept too, and no more than that"
    );
    let second = agent.store.base(GAME).await.unwrap().unwrap().version;
    assert_eq!(detail["head"], second.as_str());
    assert_eq!(outcome, Outcome::Uploaded);
    assert_eq!(detail["conflict"], false);
}

/// Steam Cloud games are not loaded, but what the server lost is uploaded again.
#[tokio::test]
async fn a_steam_cloud_game_is_backed_up_again() {
    let (lost, m) = (server().await, Mirror::new());
    let pc = pc(&lost, "desktop", true).await;
    pc.write_save("old");
    sync(&pc.agent, Mode::Background).await;
    m.copy(&lost).await;
    pc.write_save("newest");
    sync(&pc.agent, Mode::Background).await;
    let s = m.rebuild().await;
    let agent = paired_again(&s, &pc).await;
    sync(&agent, Mode::Background).await;
    assert_eq!(pc.read_save().as_deref(), Some("newest"));
    assert!(server_contents(&s, GAME).await.contains(&"newest".to_string()));
}

/// Loaded by hand before the PC synced: what it had is a version, the choice stands.
#[tokio::test]
async fn a_load_by_hand_keeps_the_lost_state() {
    let (lost, m) = (server().await, Mirror::new());
    let pc = pc(&lost, "desktop", false).await;
    pc.write_save("old");
    sync(&pc.agent, Mode::Background).await;
    m.copy(&lost).await;
    pc.write_save("newest");
    sync(&pc.agent, Mode::Background).await;
    let s = m.rebuild().await;
    let old = s.game(GAME).await["head"].as_str().unwrap().to_string();
    let agent = paired_again(&s, &pc).await;
    agent.restore_version(GAME, &old).await.unwrap();
    assert_eq!(pc.read_save().as_deref(), Some("old"));
    assert!(server_contents(&s, GAME).await.contains(&"newest".to_string()));
    assert_eq!(s.game(GAME).await["conflict"], false);
}

/// A PC that is only backed up still has "old", the others went on. The rebuilt server does not
/// know that, and retention took "old": to the trash, or for good.
async fn what_a_pc_holds_is_kept(for_good: bool) {
    let (lost, m) = (server().await, Mirror::new());
    let (a, b) = (pc(&lost, "desktop", false).await, pc(&lost, "deck", false).await);
    lost.set_mode(GAME, Some("backup"), &[&a, &b]).await;
    for pc in [&a, &b] {
        pc.write_save("old");
        sync(&pc.agent, Mode::Background).await;
    }
    m.copy(&lost).await;
    let s = m.rebuild().await;
    let agent_a = paired_again(&s, &a).await;
    a.write_save("newer");
    sync(&agent_a, Mode::Background).await;
    let everything = Policy {
        keep_all_days: 0,
        daily_days: 0,
    };
    assert_eq!(gc::trash_expired(&s.state, everything).await.unwrap(), 1);
    if for_good {
        sqlx::query("UPDATE versions SET deleted_at = '2020-01-01T00:00:00Z' WHERE deleted_at IS NOT NULL")
            .execute(&s.state.db)
            .await
            .unwrap();
        assert_eq!(gc::purge(&s.state).await.unwrap(), 1);
    }

    let agent_b = paired_again(&s, &b).await;
    assert_eq!(sync(&agent_b, Mode::Background).await, Outcome::UpToDate);
    gc::trash_expired(&s.state, everything).await.unwrap();
    let old = agent_b.store.base(GAME).await.unwrap().unwrap().version;
    let (live,): (bool,) =
        sqlx::query_as("SELECT EXISTS (SELECT 1 FROM versions WHERE id = ? AND deleted_at IS NULL)")
            .bind(old)
            .fetch_one(&s.state.db)
            .await
            .unwrap();
    assert!(live, "the PC's state can be loaded");
    assert_eq!(s.game(GAME).await["conflict"], false);
    assert_eq!(b.read_save().as_deref(), Some("old"));
}

#[tokio::test]
async fn a_state_in_the_trash_that_a_pc_holds_comes_out_again() {
    what_a_pc_holds_is_kept(false).await;
}

#[tokio::test]
async fn a_removed_state_that_a_pc_holds_is_a_version_again() {
    what_a_pc_holds_is_kept(true).await;
}
