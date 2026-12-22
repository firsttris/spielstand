//! "Keep both" of large saves goes by way of the disk. Alone in its file: the peak memory of a
//! process counts everything that runs in it.

mod common;

use common::{seen, start, version_files};
use reqwest::Method;
use serde_json::json;
use spielstand_protocol::UploadStatus;

const MB: usize = 1024 * 1024;

fn peak_memory() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmHWM:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() * 1024
}

#[tokio::test]
async fn keeping_both_does_not_hold_the_saves_in_memory() {
    let s = start().await;
    let (desktop, deck) = (s.pair("desktop").await, s.pair("deck").await);
    let work = s.dir.path();
    let (old, new) = ("a".repeat(20 * MB), "b".repeat(20 * MB));
    let (ancestor, blob) = version_files(work, "G", &[("1", &old), ("2", &old)], None, None);
    s.upload_ok(&desktop, &ancestor, &blob).await;
    let (head, blob) = version_files(work, "G", &[("1", &new), ("2", &old)], Some(&ancestor.id), None);
    s.upload_ok(&desktop, &head, &blob).await;
    let (branch, blob) = version_files(work, "G", &[("1", &old), ("2", &new)], Some(&ancestor.id), None);
    let outcome = s.upload_ok(&deck, &branch, &blob).await;
    assert_eq!(outcome.status, UploadStatus::Branch);
    drop((old, new));
    let shown = s.detail("/api/games/G").await;

    // Writing 5 there starts the peak again from what is in use now.
    std::fs::write("/proc/self/clear_refs", "5").unwrap();
    let before = peak_memory();
    let res = s
        .admin(Method::POST, "/api/games/G/keep-both")
        .json(&json!({ "seen": seen(&shown) }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    let grown = peak_memory().saturating_sub(before);
    assert!(grown < 40 * MB, "{} MB more for 40 MB of saves", grown / MB);
}
