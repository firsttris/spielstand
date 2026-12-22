//! The server was lost after it confirmed a state and before it copied it to the mirror. The PC
//! that has the state is the only one that knows it: nothing is loaded over it unasked.

mod common;

use common::*;
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_agent::{Agent, Choice, Mode, Outcome, client::Client};
use spielstand_protocol::{PairRequest, PreviousPairing};
use spielstand_server::mirror::{self, Remote};

struct Mirror {
    _dir: tempfile::TempDir,
    remote: Box<dyn Remote>,
}

impl Mirror {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let remote = mirror::remote(&dir.path().to_string_lossy(), "rclone");
        Self { _dir: dir, remote }
    }

    async fn copy(&self, s: &Server) {
        mirror::sync_once(&s.state, self.remote.as_ref()).await.unwrap();
    }

    async fn rebuild(&self) -> Server {
        let fresh = server().await;
        mirror::restore(&fresh.state, self.remote.as_ref()).await.unwrap();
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
