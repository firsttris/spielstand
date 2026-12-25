//! An open conflict on the command line, where a person or a tray icon sees it and answers it.
//! For Linux only (Windows: `windows.rs`).

#![cfg(unix)]

mod common;

use std::collections::BTreeMap;

use common::cli::{Cli, game};
use spielstand_agent::{Mode, engine::FakeScanner, settings::Sources};
use spielstand_core::portable::Anchors;

const SAVE: &str = ".local/share/Hades/save";

/// Another PC with Hades, its saves where the manifest of the command line's PC has them.
async fn deck(server: &common::Server) -> common::Pc {
    common::pc_with(server, "deck", |home| {
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: BTreeMap::from([("Hades".to_string(), vec![home.join(".local/share/Hades")])]),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_conflict_is_shown_and_answered_on_the_command_line() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    cli.save(SAVE, "desktop, day 1");
    assert!(cli.run(&["sync", "Hades"]).await.ok);
    let deck = deck(&server).await;
    deck.agent.sync_game("Hades", Mode::Background).await.unwrap();
    std::fs::write(deck.home.join(SAVE), "deck, day 4").unwrap();
    deck.agent.after_session("Hades", 600).await.unwrap();
    // The desktop played without hearing of it; nobody answered the question at the start.
    cli.save(SAVE, "desktop, day 2");
    assert!(cli.run(&["sync", "Hades"]).await.ok);

    let games = cli.run(&["games", "--json"]).await.json();
    let conflict = &game(&games, "Hades")["conflict"];
    assert_eq!(conflict["theirs"]["deviceName"], "deck", "{games}");
    let status = cli.run(&["status", "--json"]).await.json();
    assert_eq!(status["online"], true, "{status}");
    let waiting = status["conflicts"].as_array().unwrap();
    assert_eq!(waiting.len(), 1, "{status}");
    assert_eq!(waiting[0]["game"], "Hades");
    assert_eq!(waiting[0]["theirs"]["deviceName"], "deck");
    assert!(waiting[0]["mineAt"].is_string(), "{status}");
    let words = cli.run(&["status"]).await.stdout;
    assert!(words.contains("hier und auf deck gespielt"), "{words}");
    let explained = cli.run(&["explain", "Hades"]).await;
    assert!(
        explained.stdout.contains("hier und auf deck gespielt"),
        "{}",
        explained.stdout
    );
    assert!(
        explained
            .stdout
            .contains("spielstand-agent conflict \"Hades\" mine|theirs")
    );
    assert!(
        !explained.stdout.contains("neueren Stand"),
        "{}",
        explained.stdout
    );

    let answered = cli.run(&["conflict", "Hades", "theirs"]).await;
    assert!(answered.ok, "{}", answered.stderr);
    assert!(answered.stdout.contains("geladen"), "{}", answered.stdout);
    assert_eq!(
        std::fs::read_to_string(cli.home.join(SAVE)).unwrap(),
        "deck, day 4"
    );
    assert!(
        common::server_contents(&server, "Hades")
            .await
            .contains(&"desktop, day 2".to_string()),
        "the desktop's state stays a version"
    );

    let again = cli.run(&["conflict", "Hades", "mine"]).await;
    assert!(!again.ok);
    assert!(
        again.stderr.contains("keinen offenen Konflikt"),
        "{}",
        again.stderr
    );
    let games = cli.run(&["games", "--json"]).await.json();
    assert!(game(&games, "Hades")["conflict"].is_null());
    let status = cli.run(&["status", "--json"]).await.json();
    assert_eq!(status["conflicts"], serde_json::json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn keeping_this_pcs_state_makes_it_the_current_one() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    cli.save(SAVE, "desktop, day 1");
    assert!(cli.run(&["sync", "Hades"]).await.ok);
    let deck = deck(&server).await;
    deck.agent.sync_game("Hades", Mode::Background).await.unwrap();
    std::fs::write(deck.home.join(SAVE), "deck, day 4").unwrap();
    deck.agent.after_session("Hades", 600).await.unwrap();
    cli.save(SAVE, "desktop, day 2");
    assert!(cli.run(&["sync", "Hades"]).await.ok);

    let answered = cli.run(&["conflict", "Hades", "mine"]).await;
    assert!(answered.ok, "{}", answered.stderr);
    assert_eq!(
        std::fs::read_to_string(cli.home.join(SAVE)).unwrap(),
        "desktop, day 2"
    );
    deck.agent.sync_game("Hades", Mode::Background).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(deck.home.join(SAVE)).unwrap(),
        "desktop, day 2",
        "the deck follows"
    );
}

/// The page of the plugin for gaming mode may be old: what it asks about is `--seen`.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_about_a_state_that_is_no_longer_the_current_one_changes_nothing() {
    let server = common::server().await;
    let cli = Cli::paired(&server).await;
    cli.save(SAVE, "desktop, day 1");
    assert!(cli.run(&["sync", "Hades"]).await.ok);
    let deck = deck(&server).await;
    deck.agent.sync_game("Hades", Mode::Background).await.unwrap();
    std::fs::write(deck.home.join(SAVE), "deck, day 4").unwrap();
    deck.agent.after_session("Hades", 600).await.unwrap();
    cli.save(SAVE, "desktop, day 2");
    assert!(cli.run(&["sync", "Hades"]).await.ok);
    let theirs = async || {
        let status = cli.run(&["status", "--json"]).await.json();
        let id = &status["conflicts"][0]["theirs"]["id"];
        id.as_str().expect("an open conflict").to_string()
    };
    let shown = theirs().await;

    std::fs::write(deck.home.join(SAVE), "deck, day 5").unwrap();
    deck.agent.after_session("Hades", 600).await.unwrap();
    let current = theirs().await;
    assert_ne!(shown, current);
    for keep in ["mine", "theirs"] {
        let refused = cli.run(&["conflict", "--seen", &shown, "Hades", keep]).await;
        assert!(!refused.ok, "{}", refused.stdout);
        assert!(refused.stderr.contains("nichts geändert"), "{}", refused.stderr);
        assert_eq!(
            theirs().await,
            current,
            "still open, the deck's state is still the current one"
        );
        let disk = std::fs::read_to_string(cli.home.join(SAVE)).unwrap();
        assert_eq!(disk, "desktop, day 2");
    }

    let answered = cli
        .run(&["conflict", "--seen", &current, "Hades", "theirs"])
        .await;
    assert!(answered.ok, "{}", answered.stderr);
    let disk = std::fs::read_to_string(cli.home.join(SAVE)).unwrap();
    assert_eq!(disk, "deck, day 5");
}

#[tokio::test]
async fn an_answer_given_in_the_service_clears_the_trays_conflict() {
    let s = common::server().await;
    let desktop = common::pc(&s, "desktop", false).await;
    let laptop = common::pc(&s, "laptop", false).await;
    desktop.write_save("day 1");
    desktop.agent.after_session(common::GAME, 60).await.unwrap();
    laptop
        .agent
        .sync_game(common::GAME, Mode::Background)
        .await
        .unwrap();
    laptop.write_save("laptop, day 2");
    laptop.offline().after_session(common::GAME, 60).await.unwrap();
    desktop.write_save("desktop, day 2");
    desktop.agent.after_session(common::GAME, 60).await.unwrap();
    laptop
        .agent
        .sync_game(common::GAME, Mode::Background)
        .await
        .unwrap();
    let tray = laptop.agent.status.subscribe();
    assert!(tray.borrow().conflicts.contains(common::GAME));

    let answered = laptop
        .agent
        .answer_conflict(common::GAME, spielstand_agent::Choice::Mine)
        .await
        .unwrap();
    assert_eq!(answered, Some(spielstand_agent::Outcome::Uploaded));
    assert!(tray.borrow().conflicts.is_empty());
}
