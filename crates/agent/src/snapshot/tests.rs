use std::path::PathBuf;

use super::*;
use crate::engine::FakeScanner;
use spielstand_core::portable::Anchors;

struct Fixture {
    _dir: tempfile::TempDir,
    dirs: Dirs,
    store: Store,
    scanner: FakeScanner,
    save: PathBuf,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let save = home.join("game/save");
        std::fs::create_dir_all(save.parent().unwrap()).unwrap();
        std::fs::write(&save, "original").unwrap();
        let dirs = Dirs::under(dir.path());
        let store = Store::open(&dirs.db()).await.unwrap();
        let scanner = FakeScanner {
            anchors: Anchors {
                home,
                roots: vec![],
                windows: None,
            },
            games: [("G".into(), vec![save.parent().unwrap().into()])].into(),
            ..Default::default()
        };
        Self {
            _dir: dir,
            dirs,
            store,
            scanner,
            save,
        }
    }

    fn request(&self) -> Request<'_> {
        Request {
            dirs: &self.dirs,
            store: &self.store,
            scanner: &self.scanner,
            device: "test",
            game: "G",
            trigger: Trigger::Manual,
            seconds: None,
        }
    }

    fn archive_count(&self) -> usize {
        std::fs::read_dir(self.dirs.outbox())
            .map(|r| r.count())
            .unwrap_or(0)
    }
}

#[tokio::test]
async fn an_unstable_attempt_retries_and_records_only_the_stable_capture() {
    let f = Fixture::new().await;
    let mut attempts = vec![];
    let meta = take(f.request(), |n, phase| {
        if matches!(phase, Phase::Read) {
            attempts.push(n);
            if n == 0 {
                std::fs::write(&f.save, "changed").unwrap();
            }
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(attempts, vec![0, 1]);
    assert_eq!(f.store.pending().await.unwrap().len(), 1);
    assert_eq!(f.archive_count(), 1);
    let pending = f.store.pending().await.unwrap().remove(0);
    let bytes = pack::unpack(&pending.blob, &meta.files).unwrap();
    assert_eq!(bytes.values().next().unwrap(), b"changed");
    assert_eq!(f.store.base("G").await.unwrap().unwrap().version, meta.id);
    assert!(
        snapshot(&f.dirs, &f.store, &f.scanner, "test", "G", Trigger::Manual, None)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(f.archive_count(), 1);
}

#[tokio::test]
async fn exhausted_captures_preserve_the_base_and_outbox() {
    for phase_to_change in [Phase::Read, Phase::Packed] {
        let f = Fixture::new().await;
        let base = Base {
            version: "existing".into(),
            content_hash: "other".into(),
        };
        f.store.set_base("G", &base).await.unwrap();
        let mut attempts = 0;
        let error = take(f.request(), |n, phase| {
            if std::mem::discriminant(&phase) == std::mem::discriminant(&phase_to_change) {
                attempts += 1;
                std::fs::write(&f.save, format!("changed {n}")).unwrap();
            }
        })
        .await
        .unwrap_err();
        assert!(error.downcast_ref::<UnstableSnapshot>().is_some());
        assert_eq!(attempts, 3);
        assert_eq!(f.store.base("G").await.unwrap(), Some(base));
        assert!(f.store.pending().await.unwrap().is_empty());
        assert_eq!(f.archive_count(), 0);
    }
}

#[tokio::test]
async fn additions_and_removals_retry_the_complete_file_set() {
    for remove in [false, true] {
        let f = Fixture::new().await;
        let other = f.save.with_file_name("other");
        if remove {
            std::fs::write(&other, "other").unwrap();
        }
        let mut attempts = vec![];
        let meta = take(f.request(), |n, phase| {
            if matches!(phase, Phase::Packed) {
                attempts.push(n);
                if n == 0 {
                    if remove {
                        std::fs::remove_file(&other).unwrap();
                    } else {
                        std::fs::write(&other, "other").unwrap();
                    }
                }
            }
        })
        .await
        .unwrap()
        .unwrap();
        assert_eq!(attempts, vec![0, 1]);
        assert_eq!(meta.files.len(), if remove { 1 } else { 2 });
        assert_eq!(f.archive_count(), 1);
    }
}

#[tokio::test]
async fn discovery_order_is_ignored_but_mapping_changes_are_rejected() {
    let f = Fixture::new().await;
    std::fs::write(f.save.with_file_name("other"), "other").unwrap();
    let mut before = disk::fresh(&f.scanner, "G", &FileNames::default()).unwrap();
    before.sources.reverse();
    let stamps = pack::fingerprints(&before.sources).unwrap();
    verify(&f.scanner, "G", &FileNames::default(), &before, &stamps).unwrap();
    before.sources[0].portable = "<home>/different".into();
    let error = verify(&f.scanner, "G", &FileNames::default(), &before, &stamps).unwrap_err();
    assert!(matches!(
        error.downcast_ref::<PackError>(),
        Some(PackError::SourceChanged(_))
    ));
}

#[tokio::test]
async fn unrelated_io_errors_are_not_retried() {
    let f = Fixture::new().await;
    std::fs::create_dir_all(f.dirs.outbox().parent().unwrap()).unwrap();
    std::fs::write(f.dirs.outbox(), "not a directory").unwrap();
    let mut attempts = 0;
    let error = take(f.request(), |_, phase| {
        if matches!(phase, Phase::Read) {
            attempts += 1;
        }
    })
    .await
    .unwrap_err();
    assert!(error.downcast_ref::<UnstableSnapshot>().is_none());
    assert_eq!(attempts, 1);
    assert!(f.store.pending().await.unwrap().is_empty());
    assert!(f.store.base("G").await.unwrap().is_none());
}

#[tokio::test]
async fn unchanged_shortcuts_are_rechecked_and_empty_games_return_none() {
    let f = Fixture::new().await;
    snapshot(&f.dirs, &f.store, &f.scanner, "test", "G", Trigger::Manual, None)
        .await
        .unwrap();
    let mut attempts = vec![];
    let meta = take(f.request(), |n, phase| {
        if matches!(phase, Phase::Read) {
            attempts.push(n);
            if n == 0 {
                std::fs::write(&f.save, "new state").unwrap();
            }
        }
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(attempts, vec![0, 1]);
    assert_eq!(meta.files[0].sha256, pack::sha256_hex(b"new state"));
    std::fs::remove_file(&f.save).unwrap();
    assert!(take(f.request(), |_, _| {}).await.unwrap().is_none());
}
