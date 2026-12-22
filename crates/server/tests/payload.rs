//! What the web UI has to download: the game page asks every few seconds.

mod common;

use common::{TestAgent, TestServer, start, start_with, version, version_files};
use reqwest::{Method, Response, header};
use serde_json::json;
use spielstand_protocol::{VersionMeta, paths};

const GAME: &str = "G";

async fn get(s: &TestServer, path: &str, encodings: &str) -> Response {
    s.admin(Method::GET, path)
        .header(header::ACCEPT_ENCODING, encodings)
        .send()
        .await
        .unwrap()
}

fn encoding(res: &Response) -> Option<&str> {
    res.headers().get(header::CONTENT_ENCODING)?.to_str().ok()
}

async fn upload(
    s: &TestServer,
    agent: &TestAgent,
    files: &[(&str, &str)],
    parent: Option<&str>,
) -> VersionMeta {
    let (meta, blob) = version_files(s.dir.path(), GAME, files, parent, None);
    s.upload_ok(agent, &meta, &blob).await;
    meta
}

#[tokio::test]
async fn the_game_page_gets_the_number_of_files_and_asks_for_the_lists_it_shows() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let v1 = upload(&s, &desktop, &[("a", "1"), ("b", "1")], None).await;
    let v2 = upload(
        &s,
        &desktop,
        &[("a", "2"), ("b", "1"), ("c", "1")],
        Some(v1.id.as_str()),
    )
    .await;

    let detail = s.detail("/api/games/G").await;
    let counts: Vec<_> = [0, 1]
        .map(|n| detail["versions"][n]["fileCount"].clone())
        .to_vec();
    assert_eq!(counts, [json!(3), json!(2)], "newest first");
    for n in [0, 1] {
        // Still a list: a page opened before the server's update reads it.
        assert_eq!(detail["versions"][n]["meta"]["files"], json!([]));
    }

    for v in [&v1, &v2] {
        let files = s.detail(&format!("/api/versions/{}/files", v.id)).await;
        assert_eq!(files, serde_json::to_value(&v.files).unwrap());
    }
    let res = get(&s, "/api/versions/none/files", "identity").await;
    assert_eq!(res.status(), 404);
    let without_session = s
        .http
        .get(format!("{}/api/versions/{}/files", s.url, v1.id))
        .send()
        .await
        .unwrap();
    assert_eq!(without_session.status(), 401);
}

#[tokio::test]
async fn agents_still_get_the_files_with_a_version() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let v1 = upload(&s, &desktop, &[("a", "1"), ("b", "1")], None).await;
    let meta: VersionMeta = s
        .agent(
            &desktop,
            Method::GET,
            &format!("{}/{}/meta", paths::VERSIONS, v1.id),
        )
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(meta.files, v1.files);
}

/// A list that cannot be read stands for one that is not read.
#[tokio::test]
async fn a_conflict_reads_the_files_of_its_sides_and_their_ancestor_only() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    let deck = s.pair("deck").await;
    let v1 = upload(&s, &desktop, &[("a", "1")], None).await;
    let v2 = upload(&s, &desktop, &[("a", "2")], Some(&v1.id)).await;
    let v3 = upload(&s, &desktop, &[("a", "3")], Some(&v2.id)).await;
    let v4 = upload(&s, &desktop, &[("a", "4")], Some(&v3.id)).await;
    let branch = upload(&s, &deck, &[("a", "2"), ("b", "deck")], Some(&v2.id)).await;
    for between in [&v1, &v3] {
        sqlx::query("UPDATE versions SET files_json = '[\"unread\"]' WHERE id = ?")
            .bind(&between.id)
            .execute(&s.state.db)
            .await
            .unwrap();
    }

    let view = s.detail("/api/games/G").await["conflictView"].clone();
    assert_eq!(view["ancestor"]["id"], json!(v2.id));
    assert_eq!(view["sides"][0]["version"], json!(v4.id));
    assert_eq!(view["sides"][0]["versionsSince"], json!(2));
    assert_eq!(view["sides"][1]["version"], json!(branch.id));
    assert_eq!(view["files"].as_array().unwrap().len(), 2);
    assert_eq!(view["canKeepBoth"], json!(true));
}

#[tokio::test]
async fn text_answers_are_compressed_for_who_can_read_it() {
    let s = start().await;
    let desktop = s.pair("desktop").await;
    upload(&s, &desktop, &[("a", "1")], None).await;

    for path in ["/api/games/G", "/api/games", "/api/devices", "/install.sh"] {
        let packed = get(&s, path, "gzip, deflate, br").await;
        assert_eq!(encoding(&packed), Some("gzip"), "{path}");
        assert_eq!(packed.headers()[header::VARY], "accept-encoding", "{path}");
        let plain = get(&s, path, "identity").await;
        assert_eq!(encoding(&plain), None, "{path}");
        assert!(packed.bytes().await.unwrap().len() < plain.bytes().await.unwrap().len());
    }
}

/// Packages are compressed already, and their length tells how far a download is.
#[tokio::test]
async fn packages_and_the_agent_go_out_as_they_are() {
    let shipped = tempfile::tempdir().unwrap();
    let s = start_with(|settings| settings.agent_dir = shipped.path().to_path_buf()).await;
    let desktop = s.pair("desktop").await;
    let (v1, blob) = version(s.dir.path(), GAME, &"save ".repeat(2_000), None);
    s.upload_ok(&desktop, &v1, &blob).await;
    let binary = vec![0u8; 100_000];
    std::fs::write(shipped.path().join("spielstand-agent-x86_64-linux"), &binary).unwrap();

    let download = get(&s, &format!("/api/versions/{}/download", v1.id), "gzip").await;
    assert_eq!(encoding(&download), None);
    assert_eq!(download.content_length(), Some(v1.blob_size));
    assert_eq!(download.bytes().await.unwrap(), std::fs::read(&blob).unwrap());

    let agent = get(&s, "/download/agent/x86_64", "gzip").await;
    assert_eq!(encoding(&agent), None);
    assert_eq!(agent.bytes().await.unwrap(), binary);
}
