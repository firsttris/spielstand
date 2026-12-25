//! Histories an older agent began, which named a file by where a link leads, and disks with a folder
//! in two spellings. For Linux only.

#![cfg(unix)]

mod common;

use common::{
    GAME, Pc,
    cli::Cli,
    make_prefix, pc_in_prefix, server,
    wine::{
        DOCUMENTS, HADES, back_up_as_before, documents, forget_names, link_documents, look_in_games, wine_pc,
    },
};
use spielstand_agent::{Mode, Outcome};

const FOLDER: &str = "My Games";
const AT_HOME: &str = "<home>/Dokumente/My Games";

async fn sync(pc: &Pc) -> Outcome {
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap()
}

async fn base(pc: &Pc) -> String {
    pc.agent.store.base(GAME).await.unwrap().unwrap().version
}

/// A PC with plain Wine and a history of these states from an older agent, all sent.
async fn plain_wine(s: &common::Server, states: &[&str]) -> (Pc, Vec<String>) {
    let pc = pc_in_prefix(s, "wine", FOLDER).await;
    link_documents(&pc, "Dokumente");
    let mut versions = vec![];
    for state in states {
        pc.write_save(state);
        versions.push(back_up_as_before(&pc, AT_HOME).await);
    }
    pc.agent.flush().await.unwrap();
    (pc, versions)
}

/// The saves of a game without a prefix, in the documents that any prefix of plain Wine links to.
#[tokio::test(flavor = "multi_thread")]
async fn a_game_of_the_home_is_backed_up_beside_a_prefix_that_links_there() {
    let s = server().await;
    let manifest = "Hades:\n  files:\n    <home>/Documents/My Games/Hades:\n      tags: [save]\n    \
                    <winDocuments>/My Games/Hades:\n      tags: [save]\n";
    let pc = Cli::named(&s, "desktop", manifest).await;
    let deck = Cli::named(&s, "deck", manifest).await;
    let save = "Documents/My Games/Hades/a.sav";
    make_prefix(&pc.home.join("Games/Other/pfx"), &["tristan"]);
    std::fs::create_dir_all(pc.home.join("Documents")).unwrap();
    let link = pc.home.join("Games/Other/pfx/drive_c/users/tristan/Documents");
    std::os::unix::fs::symlink(pc.home.join("Documents"), link).unwrap();
    look_in_games(&s).await;
    for pc in [&pc, &deck] {
        assert!(pc.run(&["games"]).await.ok);
    }
    for (n, day) in ["day 1", "day 2"].into_iter().enumerate() {
        pc.save(save, day);
        let ran = pc.run(&["sync", HADES]).await;
        assert!(ran.ok, "{} {}", ran.stdout, ran.stderr);
        assert_eq!(s.version_count(HADES).await, n as i64 + 1);
        let head = s.game(HADES).await["head"].as_str().unwrap().to_string();
        let files = s.files(&head).await;
        assert_eq!(files[0].path, format!("<home>/{save}"));
        assert!(deck.run(&["sync", HADES]).await.ok);
        assert_eq!(deck.read(save).as_deref(), Some(day));
    }
}

/// `slot1` is the same in both; which of the two folders the game reads nothing says.
#[tokio::test(flavor = "multi_thread")]
async fn folders_with_different_files_are_a_question_and_a_copy_is_none() {
    let s = server().await;
    let pc = wine_pc(&s, "desktop", &["steamuser"]).await;
    let deck = wine_pc(&s, "deck", &["steamuser"]).await;
    let docs = documents("steamuser");
    pc.save(&format!("{docs}/my games/Hades/slot1"), "one");
    pc.save(&format!("{docs}/My Games/Hades/slot2"), "two");
    let ran = pc.run(&["sync", HADES]).await;
    assert!(!ran.ok, "{}", ran.stdout);
    assert!(
        ran.stderr.contains("/My Games/Hades") && ran.stderr.contains("/my games/Hades"),
        "{}",
        ran.stderr
    );
    assert_eq!(s.version_count(HADES).await, 0);

    // Now one has all that is in the other.
    pc.save(&format!("{docs}/My Games/Hades/slot1"), "one");
    assert!(pc.run(&["sync", HADES]).await.ok);
    deck.save(&format!("{docs}/my games/hades/slot1"), "one");
    deck.run(&["sync", HADES]).await;
    let chosen = deck.run(&["conflict", HADES, "theirs"]).await;
    assert!(chosen.ok, "{} {}", chosen.stdout, chosen.stderr);
    assert_eq!(
        deck.read(&format!("{docs}/my games/hades/slot2")).as_deref(),
        Some("two")
    );
    let folders = std::fs::read_dir(deck.home.join(&docs)).unwrap().count();
    assert_eq!(folders, 1, "no folder the game does not read");
    let head = s.game(HADES).await["head"].as_str().unwrap().to_string();
    let files = s.files(&head).await;
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(files.iter().all(|f| f.path.contains("/My Games/")), "{files:?}");
}

/// A version from a PC with both folders: here the game has one, and would not see the rest.
#[tokio::test]
async fn a_version_with_two_spellings_is_not_loaded_beside_the_one_folder() {
    let s = server().await;
    let (maker, deck) = (
        pc_in_prefix(&s, "maker", FOLDER).await,
        pc_in_prefix(&s, "deck", "my games").await,
    );
    maker.write_save("one");
    sync(&maker).await;
    sync(&deck).await;
    assert_eq!(deck.read_save().as_deref(), Some("one"));

    let second = maker.home.join(DOCUMENTS).join("my games/ER0001.sl2");
    std::fs::create_dir_all(second.parent().unwrap()).unwrap();
    std::fs::write(&second, "two").unwrap();
    record_both(&maker).await;
    maker.agent.flush().await.unwrap();
    assert_eq!(sync(&maker).await, Outcome::UpToDate, "it stays as it was there");

    let held = base(&deck).await;
    let e = deck.agent.sync_game(GAME, Mode::Background).await.unwrap_err();
    assert!(e.to_string().contains("my games"), "{e:#}");
    assert_eq!(deck.read_slots().len(), 1);
    let folders = std::fs::read_dir(deck.home.join(DOCUMENTS)).unwrap().count();
    assert_eq!((folders, base(&deck).await), (1, held));

    // The person did as told.
    std::fs::rename(&second, maker.slot_file(1)).unwrap();
    std::fs::remove_dir(second.parent().unwrap()).unwrap();
    sync(&maker).await;
    assert!(matches!(sync(&deck).await, Outcome::Loaded(_)));
    assert_eq!(deck.read_slots().len(), 2);
}

/// As an agent up to 0.3.23 took both folders for the game's.
async fn record_both(pc: &Pc) {
    let store = &pc.agent.store;
    let docs = "<prefix>/drive_c/users/<user>/Documents";
    let sources =
        [("My Games/ER0000.sl2"), ("my games/ER0001.sl2")].map(|file| spielstand_core::pack::Source {
            portable: format!("{docs}/{file}"),
            path: pc.home.join(DOCUMENTS).join(file),
        });
    let blob = pc.home.with_file_name("both");
    let packed = spielstand_core::pack::pack(&sources, &blob).unwrap();
    let mut meta = pc.agent.client.meta(&base(pc).await).await.unwrap();
    meta.parent = Some(meta.id);
    meta.id = spielstand_core::new_version_id(chrono::Utc::now());
    meta.files = packed.files;
    meta.content_hash = packed.content_hash;
    meta.blob_sha256 = packed.blob_sha256;
    meta.blob_size = packed.blob_size;
    store.record(&meta, &blob).await.unwrap();
    forget_names(pc).await;
}

/// The first look after the update happens before the server is there: nothing changed.
#[tokio::test]
async fn unchanged_saves_are_no_version_without_the_server() {
    let s = server().await;
    let (wine, versions) = plain_wine(&s, &["day 1"]).await;
    assert_eq!(
        wine.offline().sync_game(GAME, Mode::Background).await.unwrap(),
        Outcome::Offline
    );
    assert_eq!(wine.agent.store.pending_count().await.unwrap(), 0);
    assert_eq!(base(&wine).await, versions[0]);
    assert_eq!(sync(&wine).await, Outcome::UpToDate);

    // Changed meanwhile: a version with the names it had, which follows on the base.
    forget_names(&wine).await;
    wine.write_save("day 2");
    wine.offline().sync_game(GAME, Mode::Background).await.unwrap();
    assert_eq!(sync(&wine).await, Outcome::UpToDate);
    let head = s.game(GAME).await;
    assert_eq!(head["conflict"], false);
    let files = s.files(head["head"].as_str().unwrap()).await;
    assert_eq!(files[0].path, format!("{AT_HOME}/ER0000.sl2"));
}

/// The names stay, and mean the documents of the prefix where that has its own.
#[tokio::test]
async fn an_older_history_goes_on_with_a_pc_whose_prefix_has_its_own_documents() {
    let s = server().await;
    let (wine, versions) = plain_wine(&s, &["day 1"]).await;
    let proton = pc_in_prefix(&s, "proton", "my games").await;
    assert_eq!(sync(&proton).await, Outcome::Loaded(versions[0].clone()));
    assert_eq!(proton.read_save().as_deref(), Some("day 1"));
    assert!(!proton.home.join("Dokumente").exists());

    proton.write_save("day 2");
    proton.write_slot(1, "new slot");
    sync(&proton).await;
    assert_eq!(sync(&wine).await, Outcome::Loaded(base(&proton).await));
    assert_eq!(wine.read_slots(), proton.read_slots());
    wine.write_save("day 3");
    sync(&wine).await;
    let files = s.files(&base(&wine).await).await;
    assert!(files.iter().all(|f| f.path.starts_with(AT_HOME)), "{files:?}");
    sync(&proton).await;
    assert_eq!(proton.read_save().as_deref(), Some("day 3"));
}

/// Another program puts an older save back: seen by the server, or found by it afterwards.
#[tokio::test]
async fn an_older_save_put_back_is_recognised() {
    for online in [true, false] {
        let s = server().await;
        let (wine, versions) = plain_wine(&s, &["day 1", "day 2"]).await;
        wine.write_save("day 3");
        sync(&wine).await;
        let newest = base(&wine).await;
        wine.write_save("day 1");
        if !online {
            wine.offline().sync_game(GAME, Mode::Background).await.unwrap();
        }
        sync(&wine).await;
        let game = s.game(GAME).await;
        assert_eq!(game["head"], newest.as_str(), "online: {online}; {versions:?}");
        assert_eq!(game["conflict"], false, "online: {online}");
        assert_eq!(wine.read_save().as_deref(), Some("day 3"), "online: {online}");
        assert_eq!(s.version_count(GAME).await, if online { 3 } else { 4 });
    }
}

/// After a conflict the PC follows a version with other names than its own had before.
#[tokio::test]
async fn an_older_save_is_recognised_under_the_names_it_had() {
    let s = server().await;
    let (wine, versions) = plain_wine(&s, &["day 1"]).await;
    let proton = pc_in_prefix(&s, "proton", "my games").await;
    proton.write_save("day 2");
    proton.offline().sync_game(GAME, Mode::Background).await.unwrap();
    proton.agent.flush().await.unwrap();
    let chosen = base(&proton).await;
    proton.agent.restore_version(GAME, &chosen).await.unwrap();
    let seen = spielstand_server::versions::continue_from;
    let game = s.game(GAME).await;
    let shown = spielstand_protocol::SeenState {
        head: game["head"].as_str().map(str::to_string),
        open_branches: serde_json::from_value(game["openBranches"].clone()).unwrap(),
    };
    seen(&s.state, GAME, &chosen, &shown).await.unwrap();
    assert_eq!(sync(&wine).await, Outcome::Loaded(chosen.clone()));

    wine.write_save("day 1");
    sync(&wine).await;
    let game = s.game(GAME).await;
    assert_eq!(game["head"], chosen.as_str());
    assert_eq!(
        (s.version_count(GAME).await, game["conflict"].clone()),
        (2, false.into()),
        "{versions:?}"
    );
    assert_eq!(
        wine.read_save().as_deref(),
        Some("day 2"),
        "the current state is back"
    );
}

/// Nothing here says where the prefix is, and at home the game would not see the saves.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_version_without_a_known_prefix_is_a_question() {
    let s = server().await;
    let wine = pc_in_prefix(&s, "wine", FOLDER).await;
    link_documents(&wine, "Dokumente");
    wine.write_save("day 1");
    let version = back_up_as_before(&wine, AT_HOME).await;
    wine.agent.flush().await.unwrap();
    let other = common::pc_with(&s, "other", |home| {
        make_prefix(&home.join("pfx"), &["steamuser"]);
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                ..Default::default()
            },
            games: [(GAME.to_string(), vec![home.join(DOCUMENTS)])].into(),
            ..Default::default()
        };
        (scanner, Default::default())
    })
    .await;
    let e = other.agent.restore_version(GAME, &version).await.unwrap_err();
    let asked = e.downcast_ref::<spielstand_agent::unclear::Unclear>();
    assert_eq!(
        asked.map(|u| &u.0),
        Some(&spielstand_protocol::GameProblem::NoPrefix),
        "{e:#}"
    );
    assert!(!other.home.join("Dokumente/My Games/ER0000.sl2").exists());
}
