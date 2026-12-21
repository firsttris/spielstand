//! Two PCs holding the same saves under different versions did not play apart: no conflict.

mod common;

use common::{start, version};
use serde_json::json;
use spielstand_protocol::UploadStatus;

const GAME: &str = "Broken Sword 5";
const GAME_PATH: &str = "/api/games/Broken%20Sword%205";

#[tokio::test]
async fn a_pc_uploading_the_head_s_saves_opens_no_conflict() {
    let s = start().await;
    let deck = s.pair("deck").await;
    let pc = s.pair("bazzite").await;
    let work = s.dir.path();
    let (v1, blob1) = version(work, GAME, "chapter 3", None);
    assert_eq!(s.upload_ok(&deck, &v1, &blob1).await.status, UploadStatus::Head);

    // The other PC's first state holds the same saves (copied, or its home written differently).
    let (p1, blob_p1) = version(work, GAME, "chapter 3", None);
    assert_eq!(p1.content_hash, v1.content_hash);
    let placed = s.upload_ok(&pc, &p1, &blob_p1).await;
    assert_eq!(placed.status, UploadStatus::Known);
    assert_eq!(placed.head.as_deref(), Some(v1.id.as_str()));
    let detail = s.detail(GAME_PATH).await;
    assert_eq!(detail["openBranches"], json!([]));
    assert_eq!(detail["conflict"], false);

    // Played on from there, the PC continues the head: its parent holds the head's saves.
    let (p2, blob_p2) = version(work, GAME, "chapter 4", Some(&p1.id));
    assert_eq!(s.upload_ok(&pc, &p2, &blob_p2).await.status, UploadStatus::Head);
    let detail = s.detail(GAME_PATH).await;
    assert_eq!(detail["head"], p2.id.as_str());
    assert_eq!(detail["openBranches"], json!([]));
}

#[tokio::test]
async fn different_saves_still_branch_and_a_head_reaching_them_closes_the_conflict() {
    let s = start().await;
    let deck = s.pair("deck").await;
    let pc = s.pair("bazzite").await;
    let work = s.dir.path();
    let (v1, blob1) = version(work, GAME, "one", None);
    s.upload_ok(&deck, &v1, &blob1).await;
    let (v2, blob2) = version(work, GAME, "deck", Some(&v1.id));
    s.upload_ok(&deck, &v2, &blob2).await;
    let (b1, blob_b1) = version(work, GAME, "pc", Some(&v1.id));
    assert_eq!(s.upload_ok(&pc, &b1, &blob_b1).await.status, UploadStatus::Branch);
    assert_eq!(s.detail(GAME_PATH).await["openBranches"], json!([b1.id]));

    // The deck gets the PC's saves by another way and uploads them: nothing is left to choose.
    let (v3, blob3) = version(work, GAME, "pc", Some(&v2.id));
    assert_eq!(s.upload_ok(&deck, &v3, &blob3).await.status, UploadStatus::Head);
    let detail = s.detail(GAME_PATH).await;
    assert_eq!(detail["head"], v3.id.as_str());
    assert_eq!(detail["openBranches"], json!([]));
}

#[tokio::test]
async fn a_pc_holding_the_head_s_saves_is_current_not_behind() {
    let s = start().await;
    let deck = s.pair("deck").await;
    let pc = s.pair("bazzite").await;
    let work = s.dir.path();
    let (v1, blob1) = version(work, GAME, "chapter 3", None);
    s.upload_ok(&deck, &v1, &blob1).await;
    let (p1, blob_p1) = version(work, GAME, "chapter 3", None);
    assert_eq!(s.upload_ok(&pc, &p1, &blob_p1).await.status, UploadStatus::Known);

    let detail = s.detail(GAME_PATH).await;
    let pc_row = detail["locations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["deviceName"] == "bazzite")
        .unwrap();
    assert_eq!(pc_row["isCurrent"], true, "{pc_row}");
    let games = s.detail("/api/games").await;
    let game = games
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["id"] == GAME)
        .unwrap();
    assert_eq!(game["behind"], json!([]));
}

#[tokio::test]
async fn a_disk_reaching_the_state_a_pc_continued_by_saves_is_no_overwrite() {
    let s = start().await;
    let deck = s.pair("deck").await;
    let pc = s.pair("bazzite").await;
    let work = s.dir.path();
    let (v1, blob1) = version(work, GAME, "chapter 3", None);
    s.upload_ok(&deck, &v1, &blob1).await;
    let (p1, blob_p1) = version(work, GAME, "chapter 3", None);
    s.upload_ok(&pc, &p1, &blob_p1).await;
    let (p2, blob_p2) = version(work, GAME, "chapter 4", Some(&p1.id));
    assert_eq!(s.upload_ok(&pc, &p2, &blob_p2).await.status, UploadStatus::Head);

    // Another program copies the PC's newer saves onto the deck, whose base is still v1.
    let known: spielstand_protocol::KnownResponse = s
        .agent(&deck, reqwest::Method::POST, spielstand_protocol::paths::KNOWN)
        .json(&json!({ "game": GAME, "contentHash": p2.content_hash, "base": v1.id }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(known.version.as_deref(), Some(p2.id.as_str()));
    assert!(
        known.descends_from_base,
        "the head continues v1's saves: {known:?}"
    );
}
