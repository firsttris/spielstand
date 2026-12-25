//! A game whose names in the home's documents (`<home>/Documents/…`) lead to another place than before:
//! to the documents of a prefix once the home has no save, or back. For Linux only.

#![cfg(unix)]

mod common;

use common::{
    GAME, Pc,
    cli::Cli,
    server, server_contents,
    wine::{AT_HOME, HADES, MANIFEST, NATIVE_TOO, PROTON, pc_with_two_places, synced, two_place_pc},
};
use spielstand_agent::{Mode, Outcome};

async fn sync(pc: &Pc) -> Outcome {
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap()
}

/// The names in the home's documents mean the prefix's once the home has no save. What the Windows
/// version began there does not follow on the native one's save.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_begun_in_a_prefix_does_not_follow_on_one_gone_from_the_home() {
    let (home, proton) = (format!("{AT_HOME}/a.sav"), format!("{PROTON}/a.sav"));
    for (from, to) in [(&home, &proton), (&proton, &home)] {
        let s = server().await;
        let first = Cli::named(&s, "first", NATIVE_TOO).await;
        first.save(&home, "day 1");
        synced(&first).await;
        // Without a save in the home, its names mean the prefix's documents here.
        let pc = two_place_pc(&s, "pc", NATIVE_TOO, false, false).await;
        pc.save(from, "day 1");
        synced(&pc).await;
        assert_eq!(s.version_count(HADES).await, 1);
        pc.save(from, "day 2");
        synced(&pc).await;
        synced(&first).await;
        assert_eq!(first.read(&home).as_deref(), Some("day 2"));

        std::fs::remove_file(pc.home.join(from)).unwrap();
        pc.save(to, "begun anew");
        for _ in 0..2 {
            pc.run(&["sync", HADES]).await;
            synced(&first).await;
        }
        assert_eq!(first.read(&home).as_deref(), Some("day 2"), "{from}");
        assert_eq!(pc.read(to).as_deref(), Some("begun anew"), "{from}");
        assert_eq!(s.game(HADES).await["conflict"], true, "{from}");
        assert!(server_contents(&s, HADES).await.contains(&"begun anew".into()));
    }
}

/// The same in a history that began in the prefix, whose names are the prefix's own.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_begun_in_the_home_does_not_follow_on_one_gone_from_the_prefix() {
    let s = server().await;
    let pc = two_place_pc(&s, "pc", NATIVE_TOO, false, false).await;
    let other = two_place_pc(&s, "other", NATIVE_TOO, false, false).await;
    let (home, proton) = (format!("{AT_HOME}/a.sav"), format!("{PROTON}/a.sav"));
    pc.save(&proton, "day 1");
    synced(&pc).await;
    synced(&other).await;
    assert_eq!(other.read(&proton).as_deref(), Some("day 1"));

    std::fs::remove_file(pc.home.join(&proton)).unwrap();
    pc.save(&home, "begun anew");
    for _ in 0..2 {
        pc.run(&["sync", HADES]).await;
        synced(&other).await;
    }
    assert_eq!(other.read(&proton).as_deref(), Some("day 1"));
    assert_eq!(pc.read(&home).as_deref(), Some("begun anew"));
    assert_eq!(s.game(HADES).await["conflict"], true);
    assert!(server_contents(&s, HADES).await.contains(&"begun anew".into()));
}

/// The same where plain Wine linked a prefix to the home, by which the home's save has the name of one in
/// a prefix.
#[tokio::test(flavor = "multi_thread")]
async fn a_prefix_that_links_to_the_home_is_not_taken_for_one_that_does_not() {
    let (home, proton) = (format!("{AT_HOME}/a.sav"), format!("{PROTON}/a.sav"));
    for (from, to) in [(&home, &proton), (&proton, &home)] {
        let s = server().await;
        let pc = two_place_pc(&s, "pc", MANIFEST, true, false).await;
        let other = two_place_pc(&s, "other", MANIFEST, false, false).await;
        pc.save(from, "day 1");
        synced(&pc).await;
        other.save(&proton, "day 1");
        synced(&other).await;
        assert_eq!(s.version_count(HADES).await, 1, "{from}");
        std::fs::remove_file(pc.home.join(from)).unwrap();
        pc.save(to, "begun anew");
        for _ in 0..2 {
            pc.run(&["sync", HADES]).await;
            synced(&other).await;
        }
        assert_eq!(other.read(&proton).as_deref(), Some("day 1"), "{from}");
        assert_eq!(s.game(HADES).await["conflict"], true, "{from}");
        assert!(server_contents(&s, HADES).await.contains(&"begun anew".into()));
    }
}

/// Of a save in the home and one in a prefix the latter goes: the home's does not take its name, though
/// another prefix's link leads there.
#[tokio::test]
async fn the_homes_save_does_not_take_the_name_of_one_gone_from_a_prefix() {
    let s = server().await;
    let pc = pc_with_two_places(&s, "pc", true).await;
    let other = pc_with_two_places(&s, "other", true).await;
    pc.write_slot(0, "home 1");
    pc.write_slot(1, "prefix 1");
    sync(&pc).await;
    sync(&other).await;
    assert_eq!(other.read_slots(), pc.read_slots());
    std::fs::remove_file(pc.slot_file(1)).unwrap();
    pc.write_slot(0, "home 2");
    sync(&pc).await;
    sync(&other).await;
    assert_eq!(other.read_slots(), pc.read_slots());
    assert_eq!(s.game(GAME).await["conflict"], false);
}

/// Moved with its content, or with one of the two places on another disk, it is the same save.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_moved_with_its_content_is_no_question() {
    let s = server().await;
    let pc = two_place_pc(&s, "pc", NATIVE_TOO, false, false).await;
    let (home, proton) = (format!("{AT_HOME}/a.sav"), format!("{PROTON}/a.sav"));
    pc.save(&home, "day 1");
    synced(&pc).await;
    let disk = pc.root.join("disk");
    std::fs::rename(pc.home.join("Documents"), &disk).unwrap();
    std::os::unix::fs::symlink(&disk, pc.home.join("Documents")).unwrap();
    pc.save(&home, "day 2");
    synced(&pc).await;
    assert_eq!(s.version_count(HADES).await, 2);
    std::fs::remove_file(pc.home.join(&home)).unwrap();
    pc.save(&proton, "day 2");
    synced(&pc).await;
    assert_eq!(s.version_count(HADES).await, 2);
    pc.save(&proton, "day 3");
    synced(&pc).await;
    assert_eq!(s.version_count(HADES).await, 3);
    assert_eq!(s.game(HADES).await["conflict"], false);
}

/// Up to 0.3.23, where the names led was not noted: neither a question nor a version.
#[tokio::test]
async fn where_the_names_led_is_not_asked_after_the_update() {
    let s = server().await;
    let pc = pc_with_two_places(&s, "pc", false).await;
    pc.write_slot(0, "one");
    sync(&pc).await;
    let db = format!("sqlite://{}", pc.agent.dirs.db().display());
    let db = sqlx::SqlitePool::connect(&db).await.unwrap();
    for origins in [None, Some("{}")] {
        let forgotten = sqlx::query("UPDATE bases SET origins = ?").bind(origins);
        forgotten.execute(&db).await.unwrap();
        assert_eq!(sync(&pc).await, Outcome::UpToDate);
        assert_eq!(s.version_count(GAME).await, 1);
    }
    sqlx::query("UPDATE bases SET origins = '{}'")
        .execute(&db)
        .await
        .unwrap();
    pc.write_slot(0, "two");
    sync(&pc).await;
    assert_eq!(s.game(GAME).await["conflict"], false);
    assert_eq!(s.version_count(GAME).await, 2);
}
