//! Old files go after 30 days, and only those nobody needs.

mod common;

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use common::{GAME, Pc, pc, server};
use spielstand_agent::Outcome;

fn days(n: u64) -> Duration {
    Duration::from_secs(n * 24 * 3600)
}

fn put(file: PathBuf) -> PathBuf {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "x").unwrap();
    file
}

fn packages(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    names.sort();
    names
}

/// The day before `now` nothing was old; then `now` comes.
async fn tidy_twice(pc: &Pc, now: SystemTime) -> usize {
    pc.agent.tidy_at(now - days(1)).await.unwrap();
    pc.agent.tidy_at(now).await.unwrap()
}

#[tokio::test]
async fn old_packages_and_trash_go_but_never_a_base_or_what_waits() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    for content in ["v1", "v2"] {
        desktop.write_save(content);
        desktop.agent.after_session(GAME, 60).await.unwrap();
    }
    let dirs = desktop.agent.dirs.clone();
    let base = desktop.agent.store.base(GAME).await.unwrap().unwrap().version;
    assert_eq!(packages(&dirs.cache()).len(), 2);
    // A version that waits, its package in the cache already (its upload was cut short).
    desktop.write_save("v3");
    desktop.offline().after_session(GAME, 60).await.unwrap();
    let unsent = desktop.agent.store.pending().await.unwrap().remove(0);
    let mut old_base = desktop.agent.store.base(GAME).await.unwrap().unwrap();
    old_base.version = base.clone();
    desktop.agent.store.set_base(GAME, &old_base).await.unwrap();
    std::fs::rename(&unsent.blob, dirs.cache().join(unsent.blob.file_name().unwrap())).unwrap();
    put(dirs.outbox().join("rejected/r1.tar.zst"));
    put(dirs.outbox().join("rejected/r1.json"));
    let trash = put(dirs.trash().join("20200101T000000-g/deep/save.sav"));
    let foreign = put(dirs.cache().join("notes.txt"));

    let now = SystemTime::now();
    assert_eq!(tidy_twice(&desktop, now + days(29)).await, 0, "nothing is old");
    assert_eq!(desktop.agent.tidy_at(now + days(31)).await.unwrap(), 4);
    let mut kept = vec![
        format!("{base}.tar.zst"),
        format!("{}.tar.zst", unsent.meta.id),
        "notes.txt".to_string(),
    ];
    kept.sort();
    assert_eq!(packages(&dirs.cache()), kept);
    assert!(foreign.exists(), "not the agent's");
    assert!(packages(&dirs.outbox().join("rejected")).is_empty());
    assert!(!trash.exists() && dirs.trash().exists());
}

/// A save in the trash keeps its own time, which can be years old, and a package that waited long
/// for its upload is as old as its game's last session.
#[tokio::test]
async fn the_age_counts_from_when_a_file_was_put_there() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let now = SystemTime::now();
    let trashed = put(desktop.agent.dirs.trash().join("20200101T000000-g/save.sav"));
    let cached = put(desktop.agent.dirs.cache().join("v0.tar.zst"));
    for file in [&trashed, &cached] {
        let file = std::fs::File::open(file).unwrap();
        file.set_modified(now - days(400)).unwrap();
    }
    assert_eq!(tidy_twice(&desktop, now + days(20)).await, 0);
    assert!(trashed.exists() && cached.exists());
}

/// After a month off, or with a clock that is wrong, the first look removes nothing.
#[tokio::test]
async fn a_jump_of_the_clock_removes_nothing() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let file = put(desktop.agent.dirs.cache().join("v0.tar.zst"));
    let now = SystemTime::now();
    desktop.agent.tidy_at(now).await.unwrap();
    assert_eq!(desktop.agent.tidy_at(now + days(4000)).await.unwrap(), 0);
    // The clock was put right.
    assert_eq!(desktop.agent.tidy_at(now + days(1)).await.unwrap(), 0);
    assert_eq!(desktop.agent.tidy_at(now + days(2)).await.unwrap(), 0);
    assert!(file.exists());
}

/// The state put back when a load fails still works when everything old is gone, and so does
/// loading a version whose package went.
#[tokio::test]
async fn versions_load_after_the_old_packages_went() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    let v1 = s.game(GAME).await["head"].as_str().unwrap().to_string();
    desktop.write_save("v2");
    assert_eq!(
        desktop.agent.after_session(GAME, 60).await.unwrap(),
        Outcome::Uploaded
    );
    assert_eq!(tidy_twice(&desktop, SystemTime::now() + days(40)).await, 1);
    desktop.agent.restore_version(GAME, &v1).await.unwrap();
    assert_eq!(desktop.read_save().as_deref(), Some("v1"));
}
