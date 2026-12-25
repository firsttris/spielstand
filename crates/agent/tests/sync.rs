mod common;

use common::{GAME, pc, server, server_contents};
use spielstand_agent::{Choice, Mode, Outcome};

#[tokio::test]
async fn saves_follow_the_player_between_two_pcs() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    let laptop = pc(&s, "laptop", false).await;

    desktop.write_save("level 1");
    desktop.agent.prepare_launch(GAME).await;
    desktop.write_save("level 2");
    assert_eq!(
        desktop.agent.after_session(GAME, 600).await.unwrap(),
        Outcome::Uploaded
    );

    let outcome = laptop.agent.prepare_launch(GAME).await;
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(laptop.read_save().as_deref(), Some("level 2"));
    laptop.write_save("level 3");
    assert_eq!(
        laptop.agent.after_session(GAME, 900).await.unwrap(),
        Outcome::Uploaded
    );

    assert!(matches!(
        desktop.agent.prepare_launch(GAME).await,
        Outcome::Loaded(_)
    ));
    assert_eq!(desktop.read_save().as_deref(), Some("level 3"));
    assert_eq!(desktop.agent.prepare_launch(GAME).await, Outcome::UpToDate);
    assert!(
        desktop.ui.asked.lock().unwrap().is_empty(),
        "no questions on a clean hand-over"
    );

    let contents = server_contents(&s, GAME).await;
    for c in ["level 1", "level 2", "level 3"] {
        assert!(contents.iter().any(|x| x == c), "{c} lost");
    }
}

#[tokio::test]
async fn playing_on_both_asks_and_keeps_both() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    let laptop = pc(&s, "laptop", false).await;
    desktop.write_save("shared");
    desktop.agent.after_session(GAME, 1).await.unwrap();
    laptop.agent.prepare_launch(GAME).await;

    // Laptop plays offline, desktop plays online.
    laptop.write_save("laptop progress");
    assert_eq!(
        laptop.offline().after_session(GAME, 60).await.unwrap(),
        Outcome::Offline
    );
    desktop.write_save("desktop progress");
    desktop.agent.after_session(GAME, 60).await.unwrap();

    // Back online, the laptop starts the game and chooses the desktop's state.
    laptop.ui.answers.lock().unwrap().push_back(Choice::Theirs);
    let outcome = laptop.agent.prepare_launch(GAME).await;
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(laptop.read_save().as_deref(), Some("desktop progress"));
    assert_eq!(laptop.ui.asked.lock().unwrap().len(), 1);
    assert_eq!(
        *laptop.ui.asked_about.lock().unwrap(),
        ["zentrale"],
        "the question names the other PC, not its id"
    );

    let contents = server_contents(&s, GAME).await;
    assert!(
        contents.iter().any(|c| c == "laptop progress"),
        "the laptop's branch must survive"
    );
    assert!(contents.iter().any(|c| c == "desktop progress"));

    // The conflict is closed; the next start is quiet.
    assert_eq!(laptop.agent.prepare_launch(GAME).await, Outcome::UpToDate);
}

#[tokio::test]
async fn keeping_mine_makes_it_the_head_for_everyone() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    let laptop = pc(&s, "laptop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 1).await.unwrap();
    laptop.agent.prepare_launch(GAME).await;
    laptop.write_save("laptop wins");
    laptop.offline().after_session(GAME, 1).await.unwrap();
    desktop.write_save("desktop");
    desktop.agent.after_session(GAME, 1).await.unwrap();

    laptop.ui.answers.lock().unwrap().push_back(Choice::Mine);
    assert_eq!(laptop.agent.prepare_launch(GAME).await, Outcome::Uploaded);
    assert_eq!(laptop.read_save().as_deref(), Some("laptop wins"));

    assert!(matches!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::Loaded(_)
    ));
    assert_eq!(desktop.read_save().as_deref(), Some("laptop wins"));
}

#[tokio::test]
async fn no_answer_keeps_the_local_state_and_the_conflict_open() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    let laptop = pc(&s, "laptop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 1).await.unwrap();
    laptop.agent.prepare_launch(GAME).await;
    laptop.write_save("local");
    laptop.offline().after_session(GAME, 1).await.unwrap();
    desktop.write_save("remote");
    desktop.agent.after_session(GAME, 1).await.unwrap();

    assert!(matches!(
        laptop.agent.prepare_launch(GAME).await,
        Outcome::Conflict { .. }
    ));
    assert_eq!(laptop.read_save().as_deref(), Some("local"));
    // In the background the open branch is never overwritten.
    assert!(matches!(
        laptop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::Conflict { .. }
    ));
    assert_eq!(laptop.read_save().as_deref(), Some("local"));
}

#[tokio::test]
async fn a_missed_session_end_is_caught_up() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    desktop.write_save("before crash");
    desktop.agent.after_session(GAME, 1).await.unwrap();
    desktop.write_save("written, then power cut");
    assert_eq!(
        desktop.agent.sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::Uploaded
    );
    assert!(
        server_contents(&s, GAME)
            .await
            .iter()
            .any(|c| c == "written, then power cut")
    );
}

#[tokio::test]
async fn steam_cloud_games_are_backed_up_but_not_overwritten() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", true).await;
    let laptop = pc(&s, "laptop", true).await;
    desktop.write_save("cloud game");
    desktop.agent.after_session(GAME, 1).await.unwrap();
    assert_eq!(
        laptop.agent.prepare_launch(GAME).await,
        Outcome::SkippedSteamCloud
    );
    assert_eq!(laptop.read_save(), None);
}

#[tokio::test]
async fn loading_keeps_what_was_on_disk_and_moves_extras_to_the_trash() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    let laptop = pc(&s, "laptop", false).await;
    desktop.write_save("the real one");
    desktop.agent.after_session(GAME, 1).await.unwrap();

    // The laptop has an unrelated extra file and no base: that is a conflict, choose theirs.
    let extra = laptop.home.join(".local/share/EldenRing/old-backup.sl2");
    std::fs::create_dir_all(extra.parent().unwrap()).unwrap();
    std::fs::write(&extra, "stray").unwrap();
    laptop.ui.answers.lock().unwrap().push_back(Choice::Theirs);
    laptop.agent.prepare_launch(GAME).await;
    assert_eq!(laptop.read_save().as_deref(), Some("the real one"));
    assert!(!extra.exists());
    let trashed = std::fs::read_dir(laptop.agent.dirs.trash()).unwrap().count();
    assert_eq!(trashed, 1);
    assert!(
        server_contents(&s, GAME).await.iter().any(|c| c == "stray"),
        "the stray state was snapshotted"
    );
}

#[tokio::test]
async fn the_server_being_away_never_blocks_the_game() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    desktop.write_save("before the trip");
    let offline = desktop.offline();
    // The state found before the game starts is kept even without the server...
    assert_eq!(offline.prepare_launch(GAME).await, Outcome::Offline);
    desktop.write_save("offline play");
    // ...and so is the one the session leaves behind.
    assert_eq!(offline.after_session(GAME, 5).await.unwrap(), Outcome::Offline);
    assert_eq!(desktop.agent.store.pending_count().await.unwrap(), 2);
    desktop.agent.flush().await.unwrap();
    assert_eq!(desktop.agent.store.pending_count().await.unwrap(), 0);
    let contents = server_contents(&s, GAME).await;
    assert!(contents.iter().any(|c| c == "before the trip"));
    assert!(contents.iter().any(|c| c == "offline play"));
}

/// Keys and passwords are never a save: a path that leads there backs nothing up, and a version
/// holding such a file, whoever made it, is not written.
#[tokio::test]
async fn nothing_is_backed_up_from_or_written_into_the_folders_for_keys() {
    let s = server().await;
    let leaky = common::pc_with(&s, "leaky", |home| {
        let mut games = std::collections::BTreeMap::new();
        games.insert(GAME.to_string(), vec![home.join(".ssh")]);
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games,
            ..Default::default()
        };
        (scanner, spielstand_agent::settings::Sources::default())
    })
    .await;
    std::fs::create_dir_all(leaky.home.join(".ssh")).unwrap();
    std::fs::write(leaky.home.join(".ssh/id_ed25519"), "SECRET").unwrap();
    leaky.agent.after_session(GAME, 60).await.unwrap();
    assert_eq!(s.version_count(GAME).await, 0, "nothing was backed up");

    // A version made by hand with a file for `~/.ssh`.
    let file = s.dir.path().join("authorized_keys");
    std::fs::write(&file, "ssh-ed25519 AAAA intruder").unwrap();
    let blob = s.dir.path().join("v.tar.zst");
    let packed = spielstand_core::pack::pack(
        &[spielstand_core::pack::Source {
            portable: "<home>/.ssh/authorized_keys".into(),
            path: file,
        }],
        &blob,
    )
    .unwrap();
    let meta = spielstand_protocol::VersionMeta {
        id: spielstand_core::new_version_id(chrono::Utc::now()),
        game: GAME.into(),
        parent: None,
        device: leaky.agent.config.device_id.clone(),
        created_at: chrono::Utc::now(),
        trigger: spielstand_protocol::Trigger::Manual,
        session_seconds: None,
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: None,
        title: None,
        merged_from: None,
    };
    leaky.agent.client.upload(&meta, &blob).await.unwrap();
    let deck = pc(&s, "deck", false).await;
    assert!(deck.agent.sync_game(GAME, Mode::Background).await.is_err());
    assert!(!deck.home.join(".ssh/authorized_keys").exists(), "not written");
}

#[tokio::test]
async fn a_save_whose_name_contains_two_dots_is_backed_up_and_restored() {
    let s = server().await;
    let desktop = pc(&s, "zentrale", false).await;
    let laptop = pc(&s, "laptop", false).await;
    let name = "Slot..1.sav";
    let file = desktop.save_file().with_file_name(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "dotted").unwrap();

    let outcome = desktop.agent.after_session(GAME, 60).await;
    assert!(matches!(outcome, Ok(Outcome::Uploaded)), "{outcome:?}");
    // A refused upload would stay at the head of the outbox and hold back every later one.
    assert!(desktop.agent.store.pending().await.unwrap().is_empty());

    let outcome = laptop.agent.prepare_launch(GAME).await;
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    let restored = laptop.save_file().with_file_name(name);
    assert_eq!(std::fs::read_to_string(restored).unwrap(), "dotted");
}

/// A pass shares the heads it fetched, but not past what this agent did itself: after its own
/// upload, the head it fetched before is older than the disk, and loading it would go back.
#[tokio::test]
async fn a_pass_fetches_the_heads_again_after_this_pc_uploaded() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let pass = desktop.agent.pass();
    let sync = || desktop.agent.sync_in(GAME, Mode::Background, Some(&pass));
    assert_eq!(sync().await.unwrap(), Outcome::UpToDate);
    desktop.write_save("v2");
    assert_eq!(
        desktop.agent.after_session(GAME, 60).await.unwrap(),
        Outcome::Uploaded
    );
    assert_eq!(sync().await.unwrap(), Outcome::UpToDate);
    assert_eq!(desktop.read_save().as_deref(), Some("v2"));
}

/// Two people, one slot each: both slots changed on different PCs without a sync in between.
/// "Keep both" in the web UI puts both changes on both PCs, and what is played next builds on it.
#[tokio::test]
async fn keeping_both_slots_brings_each_pcs_progress_to_the_other() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc(&s, "deck", false).await;
    desktop.write_slot(0, "anna, day 1");
    desktop.write_slot(1, "ben, day 1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();

    desktop.write_slot(0, "anna, day 9");
    desktop.agent.after_session(GAME, 600).await.unwrap();
    deck.write_slot(1, "ben, day 5");
    deck.offline().after_session(GAME, 300).await.unwrap();
    let outcome = deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Conflict { .. }), "{outcome:?}");

    let shown = s.game(GAME).await;
    let branch = shown["openBranches"][0].as_str().unwrap().to_string();
    assert_eq!(shown["conflictView"]["canKeepBoth"], true);
    let res = s
        .admin(
            reqwest::Method::POST,
            &format!("/api/games/{}/keep-both", common::urlencode(GAME)),
        )
        .json(
            &serde_json::json!({ "seen": { "head": shown["head"], "openBranches": shown["openBranches"] } }),
        )
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());

    for pc in [&desktop, &deck] {
        let outcome = pc.agent.sync_game(GAME, Mode::Background).await.unwrap();
        assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
        assert_eq!(
            pc.read_slots().into_values().collect::<Vec<_>>(),
            ["anna, day 9", "ben, day 5"]
        );
    }
    assert!(
        s.game(GAME).await["alerts"].as_array().unwrap().is_empty(),
        "loading the merged state replaced nothing older"
    );

    // The deck plays on offline before it hears of anything new: the next conflict is measured
    // from the merged state, which holds the deck's earlier progress.
    deck.write_slot(1, "ben, day 6");
    deck.offline().after_session(GAME, 120).await.unwrap();
    desktop.write_slot(0, "anna, day 10");
    desktop.agent.after_session(GAME, 120).await.unwrap();
    deck.agent.sync_game(GAME, Mode::Background).await.unwrap();
    let view = &s.game(GAME).await["conflictView"];
    let merged = s.game(GAME).await["versions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["meta"]["mergedFrom"] == branch.as_str())
        .unwrap()["meta"]["id"]
        .clone();
    assert_eq!(view["ancestor"]["id"], merged);
    assert_eq!(view["canKeepBoth"], true);
}

/// Another name for a save, as a link next to it.
#[cfg(unix)]
#[tokio::test]
async fn a_save_with_a_link_to_it_next_to_it_can_be_loaded() {
    let s = server().await;
    let (deck, desktop) = (pc(&s, "deck", false).await, pc(&s, "desktop", false).await);
    for p in [&deck, &desktop] {
        p.write_slot(1, "one");
        std::os::unix::fs::symlink("ER0001.sl2", p.slot_file(0)).unwrap();
    }
    deck.agent.after_session(GAME, 60).await.unwrap();
    desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    deck.write_slot(1, "two");
    deck.agent.after_session(GAME, 60).await.unwrap();
    let outcome = desktop.agent.sync_game(GAME, Mode::Background).await.unwrap();
    assert!(matches!(outcome, Outcome::Loaded(_)), "{outcome:?}");
    assert_eq!(std::fs::read_to_string(desktop.slot_file(1)).unwrap(), "two");
}
