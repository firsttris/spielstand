//! Loading a version by hand means going on from it. What this PC had and could not send yet
//! arrives later: it is kept, and changes nothing about that.

mod common;

use common::{GAME, Pc, Server, front::Gate, pc, server, server_contents};
use spielstand_agent::{Choice, Mode, Outcome, client::Client};
use spielstand_protocol::SeenState;

/// v1 and v2 are on the server; v3 and v4 were played while it refused uploads.
async fn two_unsent(s: &Server) -> (Pc, Vec<String>) {
    let desktop = pc(s, "desktop", false).await;
    let mut heads = vec![];
    for content in ["v1", "v2"] {
        desktop.write_save(content);
        desktop.agent.after_session(GAME, 60).await.unwrap();
        heads.push(head(s).await);
    }
    s.accept_uploads(&desktop, false);
    desktop.write_save("v3");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    // Not looked at yet: the load itself backs it up.
    desktop.write_save("v4");
    (desktop, heads)
}

async fn head(s: &Server) -> String {
    s.game(GAME).await["head"].as_str().unwrap().to_string()
}

/// "Load this version" in the web UI: the server goes on from it, then the PC loads it.
async fn load(s: &Server, pc: &Pc, version: &str) {
    let now = s.game(GAME).await;
    let seen = SeenState {
        head: now["head"].as_str().map(str::to_string),
        open_branches: serde_json::from_value(now["openBranches"].clone()).unwrap(),
    };
    if seen.head.as_deref() != Some(version) {
        spielstand_server::versions::continue_from(&s.state, GAME, version, &seen)
            .await
            .unwrap();
    }
    pc.agent.restore_version(GAME, version).await.unwrap();
}

#[tokio::test]
async fn a_version_loaded_by_hand_stays_the_current_state_when_older_ones_arrive() {
    // An older version, and the one that is the current state anyway.
    for n in [0, 1] {
        let s = server().await;
        let (desktop, versions) = two_unsent(&s).await;
        load(&s, &desktop, &versions[n]).await;
        let loaded = desktop.read_save().unwrap();
        assert_eq!(loaded, format!("v{}", n + 1));

        s.accept_uploads(&desktop, true);
        assert_eq!(desktop.agent.flush().await.unwrap().len(), 2);
        let game = s.game(GAME).await;
        assert_eq!(game["head"], versions[n].as_str());
        assert_eq!(game["conflict"], false);
        assert_eq!(game["alerts"].as_array().unwrap().len(), 0);
        assert_eq!(server_contents(&s, GAME).await, ["v1", "v2", "v3", "v4"]);
        assert_eq!(
            desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
            Outcome::UpToDate
        );
        assert_eq!(desktop.read_save().unwrap(), loaded);
    }
}

#[tokio::test]
async fn what_is_played_after_the_load_is_the_current_state() {
    let s = server().await;
    let (desktop, versions) = two_unsent(&s).await;
    load(&s, &desktop, &versions[0]).await;
    desktop.write_save("v1, played on");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    s.accept_uploads(&desktop, true);
    assert_eq!(desktop.agent.flush().await.unwrap().len(), 3);
    let game = s.game(GAME).await;
    assert_eq!(game["conflict"], false);
    let base = desktop.agent.store.base(GAME).await.unwrap().unwrap();
    assert_eq!(game["head"], base.version.as_str());
    assert_eq!(desktop.read_save().as_deref(), Some("v1, played on"));
}

/// Both PCs played; the person takes the other one's state, and what this PC had by then arrives
/// after that.
#[tokio::test]
async fn the_other_pcs_state_chosen_on_this_pc_leaves_no_question_open() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    deck.write_save("deck");
    deck.agent.after_session(GAME, 60).await.unwrap();
    let theirs = head(&s).await;
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    s.accept_uploads(&desktop, false);
    desktop.write_save("v3");
    let outcome = desktop.agent.answer_conflict(GAME, Choice::Theirs).await.unwrap();
    assert_eq!(outcome, Some(Outcome::Loaded(theirs.clone())));

    s.accept_uploads(&desktop, true);
    desktop.agent.flush().await.unwrap();
    let game = s.game(GAME).await;
    assert_eq!(game["head"], theirs.as_str());
    assert_eq!(game["conflict"], false);
    assert!(server_contents(&s, GAME).await.contains(&"v3".to_string()));
}

/// Nothing was loaded: what waits is still this PC's state.
#[tokio::test]
async fn a_load_that_fails_sets_nothing_aside() {
    let s = server().await;
    let (desktop, versions) = two_unsent(&s).await;
    let package = spielstand_server::versions::meta(&s.state.db, &versions[1])
        .await
        .unwrap()
        .unwrap();
    // The package in the cache is fine, but the file list names a file it does not hold.
    let mut files = package.files.clone();
    files[0].sha256 = "0".repeat(64);
    sqlx::query("UPDATE versions SET files_json = ? WHERE id = ?")
        .bind(serde_json::to_string(&files).unwrap())
        .bind(&versions[1])
        .execute(&s.state.db)
        .await
        .unwrap();
    assert!(desktop.agent.restore_version(GAME, &versions[1]).await.is_err());
    assert_eq!(desktop.read_save().as_deref(), Some("v4"));
    s.accept_uploads(&desktop, true);
    desktop.agent.flush().await.unwrap();
    let base = desktop.agent.store.base(GAME).await.unwrap().unwrap();
    assert_eq!(s.game(GAME).await["head"], base.version.as_str());
}

/// The agent is stopped (an update of it, a shutdown) when a load by hand is about to begin: nothing
/// was loaded, so what waits is still this PC's state.
#[tokio::test]
async fn a_load_the_agent_stops_before_sets_nothing_aside() {
    let s = server().await;
    let (desktop, versions) = two_unsent(&s).await;
    let stopping = desktop.agent.no_write_under_way().await.unwrap();
    let load = desktop.agent.restore_version(GAME, &versions[1]);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(2), load).await;
    assert!(ended.is_err(), "it waits, and ends with the process");
    drop(stopping);

    let service = desktop.other_process().await;
    s.accept_uploads(&desktop, true);
    service.sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(desktop.read_save().as_deref(), Some("v4"));
}

/// The upload was on its way already, without a word of it, when the person loaded a version.
#[tokio::test(flavor = "multi_thread")]
async fn a_version_loaded_while_an_older_one_is_on_its_way_stays_the_current_state() {
    // An older version, and the one that is the current state anyway.
    for n in [0, 1] {
        let s = server().await;
        let (mut desktop, versions) = two_unsent(&s).await;
        s.accept_uploads(&desktop, true);
        let line = Gate::of(&s, spielstand_protocol::paths::VERSIONS).await;
        desktop.agent.client = Client::new(&line.url, desktop.agent.client.token());
        let service = desktop.agent.clone();
        let sending = tokio::spawn(async move { service.flush().await });
        line.reached().await;
        // The load's own try to send comes once everything is loaded.
        let first_through = async {
            line.reached().await;
            line.let_through(1);
            while s.version_count(GAME).await < 3 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            line.let_through(100);
        };
        tokio::join!(load(&s, &desktop, &versions[n]), first_through);
        sending.await.unwrap().unwrap();

        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
        let game = s.game(GAME).await;
        assert_eq!(desktop.read_save().unwrap(), format!("v{}", n + 1));
        assert_eq!(game["head"], versions[n].as_str());
        assert_eq!(game["conflict"], false);
    }
}
