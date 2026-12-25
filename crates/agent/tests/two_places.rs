//! A game with saves in the home's documents and in those of a prefix: a native version and a Windows
//! one, or two prefixes of which plain Wine linked one to the home. Two saves, whatever a name from an
//! older agent (`<home>/Documents/…`) could stand for. For Linux only.

#![cfg(unix)]

mod common;

use common::{
    GAME, Pc,
    cli::Cli,
    pc_in_prefix, server, server_contents,
    wine::{
        AT_HOME, DOCUMENTS, HADES, MANIFEST, NATIVE_TOO, PROTON, back_up_as_before,
        back_up_two_places_as_before, link_documents, pc_with_two_places, record_as_before, synced,
        two_place_pc,
    },
};
use spielstand_agent::{Mode, Outcome};
use spielstand_core::pack::Source;

async fn sync(pc: &Pc) -> Outcome {
    pc.agent.sync_game(GAME, Mode::Background).await.unwrap()
}

async fn base(pc: &Pc) -> String {
    pc.agent.store.base(GAME).await.unwrap().unwrap().version
}

fn write(pc: &Pc, file: &str, content: &str) {
    let path = pc.home.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

/// The prefix's save comes later, so the history starts with the home's alone.
async fn both_are_kept(manifest: &str, (linked, moved): (bool, bool), at_home: &str, in_prefix: &str) {
    let label = format!("linked: {linked}, moved: {moved}, {at_home}, {in_prefix}");
    let s = server().await;
    let pc = two_place_pc(&s, "desktop", manifest, linked, moved).await;
    let (home, proton) = (format!("{AT_HOME}/{at_home}"), format!("{PROTON}/a.sav"));
    pc.save(&home, "home 1");
    synced(&pc).await;
    pc.save(&proton, in_prefix);
    for _ in 0..3 {
        synced(&pc).await;
        assert_eq!(s.version_count(HADES).await, 2, "{label}");
    }
    pc.save(&home, "home 2, played on");
    synced(&pc).await;
    pc.save(&proton, "prefix 2, played on");
    synced(&pc).await;
    let kept = server_contents(&s, HADES).await;
    for content in ["home 1", in_prefix, "home 2, played on", "prefix 2, played on"] {
        assert!(kept.contains(&content.to_string()), "{label}: {content}");
    }
    let game = s.game(HADES).await;
    let files = s.files(game["head"].as_str().unwrap()).await;
    assert_eq!((files.len(), &game["conflict"]), (2, &false.into()), "{label}");

    let other = two_place_pc(&s, "other", manifest, linked, moved).await;
    synced(&other).await;
    for file in [&home, &proton] {
        assert_eq!(other.read(file), pc.read(file), "{label}: {file}");
    }
    assert_eq!(other.read(&format!("{PROTON}/h.sav")), None, "{label}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_of_the_home_and_one_of_a_prefix_are_both_backed_up() {
    for (manifest, linked) in [
        (NATIVE_TOO, (false, false)),
        (MANIFEST, (true, false)),
        (NATIVE_TOO, (true, false)),
        (NATIVE_TOO, (false, true)),
        (NATIVE_TOO, (true, true)),
        (MANIFEST, (true, true)),
    ] {
        both_are_kept(manifest, linked, "a.sav", "prefix 1").await;
    }
    for (manifest, linked) in [(NATIVE_TOO, (false, false)), (MANIFEST, (true, false))] {
        both_are_kept(manifest, linked, "a.sav", "home 1").await;
        both_are_kept(manifest, linked, "h.sav", "prefix 1").await;
    }
}

/// Also with the same content, and before the server says what the names in the base are.
#[tokio::test]
async fn both_from_before_are_no_new_version_after_the_update() {
    for (plain, in_prefix) in [(false, "two"), (true, "two"), (false, "one"), (true, "one")] {
        for online in [true, false] {
            let label = format!("plain: {plain}, {in_prefix}, online: {online}");
            let s = server().await;
            let pc = pc_with_two_places(&s, "pc", plain).await;
            pc.write_slot(0, "one");
            pc.write_slot(1, in_prefix);
            let before = back_up_two_places_as_before(&pc, 2).await;
            pc.agent.flush().await.unwrap();
            if !online {
                pc.offline().sync_game(GAME, Mode::Background).await.unwrap();
            }
            for _ in 0..2 {
                assert_eq!(sync(&pc).await, Outcome::UpToDate, "{label}");
            }
            assert_eq!(base(&pc).await, before, "{label}");
            assert_eq!(s.version_count(GAME).await, 1, "{label}");

            pc.write_slot(0, "played at home");
            sync(&pc).await;
            let contents = server_contents(&s, GAME).await;
            assert!(contents.contains(&"played at home".into()), "{label}");
            pc.agent.restore_version(GAME, &before).await.unwrap();
            let slots: Vec<String> = pc.read_slots().into_values().collect();
            assert_eq!(slots, ["one", in_prefix], "{label}");
        }
    }
}

/// A second PC with both gets each where it belongs, and the file of one never in the other.
#[tokio::test]
async fn both_go_where_they_belong_on_another_pc() {
    let s = server().await;
    let (a, b) = (
        pc_with_two_places(&s, "a", false).await,
        pc_with_two_places(&s, "b", true).await,
    );
    a.write_slot(0, "native 1");
    sync(&a).await;
    sync(&b).await;
    assert_eq!(b.read_slots(), a.read_slots());
    b.write_slot(1, "windows, a fresh start");
    sync(&b).await;
    assert!(matches!(sync(&a).await, Outcome::Loaded(_)));
    assert_eq!(a.read_slots(), b.read_slots());
    a.write_slot(0, "native 2");
    sync(&a).await;
    sync(&b).await;
    let slots: Vec<String> = b.read_slots().into_values().collect();
    assert_eq!(slots, ["native 2", "windows, a fresh start"]);
}

/// The game moved from plain Wine into a prefix of its own, and its folder is still in the home,
/// without a save.
#[tokio::test]
async fn a_folder_left_in_the_home_does_not_keep_saves_from_a_new_prefix() {
    let s = server().await;
    let wine = pc_in_prefix(&s, "wine", "My Games").await;
    link_documents(&wine, "Dokumente");
    wine.write_save("day 1");
    let version = back_up_as_before(&wine, "<home>/Dokumente/My Games").await;
    wine.agent.flush().await.unwrap();
    let moved = pc_in_prefix(&s, "moved", "My Games").await;
    std::fs::remove_dir(moved.home.join(DOCUMENTS).join("My Games")).unwrap();
    std::fs::create_dir_all(moved.home.join("Dokumente/My Games")).unwrap();
    assert_eq!(sync(&moved).await, Outcome::Loaded(version));
    assert_eq!(moved.read_save().as_deref(), Some("day 1"));
    assert!(!moved.home.join("Dokumente/My Games/ER0000.sl2").exists());
}

/// The version spells the folder like the copy that has less.
#[tokio::test]
async fn an_older_version_is_loaded_into_the_fuller_of_two_folders() {
    let s = server().await;
    let other = pc_in_prefix(&s, "other", "my games").await;
    other.write_save("one");
    sync(&other).await;
    let version = base(&other).await;
    let pc = pc_in_prefix(&s, "pc", "My Games").await;
    for (file, content) in [
        ("My Games/ER0000.sl2", "one"),
        ("My Games/ER0001.sl2", "two"),
        ("my games/ER0000.sl2", "one"),
    ] {
        write(&pc, &format!("{DOCUMENTS}/{file}"), content);
    }
    sync(&pc).await;
    pc.agent.restore_version(GAME, &version).await.unwrap();
    assert_eq!(pc.read_save().as_deref(), Some("one"), "the folder in use has it");
    assert_eq!(pc.read_slots().len(), 1);
    assert_eq!(sync(&pc).await, Outcome::UpToDate);
}

/// Two profiles in one prefix, of which one leads to the home: by its way through the prefix its save
/// has the name of the other's.
#[tokio::test]
async fn a_profile_linked_to_the_home_beside_one_that_is_not_hides_no_save() {
    let s = server().await;
    let pc = pc_in_prefix(&s, "pc", "G").await;
    pc.write_save("steamuser");
    write(&pc, "Documents/G/ER0000.sl2", "the home's");
    let users = pc.home.join("pfx/drive_c/users");
    std::fs::create_dir(users.join("tristan")).unwrap();
    let link = users.join("tristan/Documents");
    std::os::unix::fs::symlink(pc.home.join("Documents"), &link).unwrap();
    let scanner = spielstand_agent::engine::FakeScanner {
        anchors: pc.agent.scanner.anchors(),
        games: [(GAME.to_string(), vec![pc.home.join(DOCUMENTS), link])].into(),
        ..Default::default()
    };
    let mut agent = pc.agent.clone();
    agent.scanner = std::sync::Arc::new(scanner);
    for _ in 0..3 {
        agent.sync_game(GAME, Mode::Background).await.unwrap();
        assert_eq!(s.version_count(GAME).await, 1);
    }
    let contents = server_contents(&s, GAME).await;
    assert_eq!(contents.len(), 2, "{contents:?}");
}

/// The prefix's documents hold a file the version did not have: it is called like the rest, or the
/// home's folder would no longer stand for them.
#[tokio::test]
async fn new_files_in_a_prefix_keep_an_older_history_together() {
    let s = server().await;
    let wine = pc_in_prefix(&s, "wine", "My Games").await;
    link_documents(&wine, "Dokumente");
    write(&wine, "Dokumente/My Games/ER0000.sl2", "day 1");
    let source = Source {
        portable: "<home>/Dokumente/My Games/ER0000.sl2".into(),
        path: wine.save_file(),
    };
    record_as_before(&wine, vec![source]).await;
    wine.agent.flush().await.unwrap();
    let proton = pc_in_prefix(&s, "proton", "my games").await;
    sync(&proton).await;
    write(&proton, &format!("{DOCUMENTS}/Other/settings"), "new");
    sync(&proton).await;
    assert_eq!(sync(&proton).await, Outcome::UpToDate);
    assert_eq!(s.version_count(GAME).await, 2);
    assert!(matches!(sync(&wine).await, Outcome::Loaded(_)));
    let there = std::fs::read_to_string(wine.home.join("Dokumente/Other/settings"));
    assert_eq!(there.unwrap(), "new");
}

/// The person moved on from plain Wine to a prefix they chose. The old one still leads to the saves in
/// the home, so those would be saves of the game, too: an older state beside the one that is loaded.
#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_prefix_gets_the_saves_though_another_leads_to_the_home() {
    let s = server().await;
    let moved = two_place_pc(&s, "moved", MANIFEST, true, false).await;
    let wine = two_place_pc(&s, "wine", MANIFEST, true, false).await;
    let home = format!("{AT_HOME}/a.sav");
    wine.save(&home, "day 1");
    synced(&wine).await;
    synced(&moved).await;
    choose_proton(&moved).await;
    for (versions, day) in [(2, "day 2"), (3, "day 3")] {
        wine.save(&home, day);
        synced(&wine).await;
        for _ in 0..2 {
            synced(&moved).await;
        }
        assert_eq!(moved.read(&format!("{PROTON}/a.sav")).as_deref(), Some(day));
        assert_eq!(moved.read(&home), None, "no older state beside it");
        assert_eq!(s.version_count(HADES).await, versions);
    }
}

async fn choose_proton(pc: &Cli) {
    let prefix = pc.home.join("Games/Proton/pfx");
    let chosen = pc.run(&["choose", HADES, prefix.to_str().unwrap()]).await;
    assert!(chosen.ok, "{}", chosen.stderr);
}

/// A file only another prefix's link leads to is outside every prefix, so it was backed up up to
/// 0.3.23, and has to be from then on.
#[tokio::test(flavor = "multi_thread")]
async fn a_chosen_prefix_does_not_end_the_backup_of_the_homes_save() {
    for chosen_first in [true, false] {
        let s = server().await;
        let pc = two_place_pc(&s, "pc", MANIFEST, true, false).await;
        let (home, proton) = (format!("{AT_HOME}/a.sav"), format!("{PROTON}/a.sav"));
        if chosen_first {
            choose_proton(&pc).await;
        }
        pc.save(&home, "home 1");
        pc.save(&proton, "prefix 1");
        synced(&pc).await;
        if !chosen_first {
            choose_proton(&pc).await;
        }
        synced(&pc).await;
        assert_eq!(s.version_count(HADES).await, 1, "chosen first: {chosen_first}");
        pc.save(&home, "home 2");
        synced(&pc).await;
        pc.save(&proton, "prefix 2");
        synced(&pc).await;
        let kept = server_contents(&s, HADES).await;
        for content in ["home 1", "prefix 1", "home 2", "prefix 2"] {
            assert!(kept.contains(&content.to_string()), "{chosen_first}: {content}");
        }
        assert_eq!(s.version_count(HADES).await, 3, "chosen first: {chosen_first}");
    }
}

/// The same save in another profile of the chosen prefix counts in no version, so a load leaves it alone.
#[tokio::test(flavor = "multi_thread")]
async fn another_profiles_save_stays_when_a_state_named_by_the_home_is_loaded() {
    let s = server().await;
    let native = Cli::named(&s, "native", NATIVE_TOO).await;
    let pc = two_place_pc(&s, "pc", NATIVE_TOO, false, false).await;
    let prefix = pc.home.join("Games/Proton/pfx");
    assert!(pc.run(&["choose", HADES, prefix.to_str().unwrap()]).await.ok);
    let (home, own) = (format!("{AT_HOME}/a.sav"), format!("{PROTON}/a.sav"));
    let other = own.replace("steamuser", "tristan");
    native.save(&home, "day 1");
    synced(&native).await;
    synced(&pc).await;
    pc.save(&other, "the other profile's");
    native.save(&home, "day 2");
    synced(&native).await;
    synced(&pc).await;
    assert_eq!(pc.read(&own).as_deref(), Some("day 2"));
    assert_eq!(pc.read(&other).as_deref(), Some("the other profile's"));
}
