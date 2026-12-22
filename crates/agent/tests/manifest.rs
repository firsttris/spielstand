//! When Ludusavi's manifest is downloaded: never in front of a game that waits for its start, and
//! again and again in the service, which runs for weeks. One test, as Ludusavi keeps the folder
//! of its data in a global.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Router, routing::get};
use spielstand_agent::engine::{Download, Ludusavi, Scanner};

fn manifest(game: &str) -> String {
    format!("{game}:\n  files:\n    <home>/{game}:\n      tags: [save]\n")
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_service_and_commands_renew_the_manifest() {
    let downloads = Arc::new(AtomicUsize::new(0));
    let counter = downloads.clone();
    let app = Router::new().route(
        "/manifest.yaml",
        get(move || async move {
            counter.fetch_add(1, Ordering::SeqCst);
            manifest("New Game")
        }),
    );
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/manifest.yaml", server.local_addr().unwrap());
    tokio::spawn(axum::serve(server, app).into_future());
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_path_buf();
    let config = format!("manifest:\n  url: {url}\n");
    std::fs::write(data.join("config.yaml"), config).unwrap();
    std::fs::write(data.join("manifest.yaml"), manifest("Old Game")).unwrap();

    tokio::task::spawn_blocking(move || {
        // Old enough to be renewed: there is no note of when it was looked for last.
        let launch = Ludusavi::open(&data, Download::WhenMissing).unwrap();
        assert_eq!(downloads.load(Ordering::SeqCst), 0);
        assert!(launch.in_manifest("Old Game"));

        let service = launch.in_background().unwrap();
        service.games_with_saves();
        assert_eq!(downloads.load(Ordering::SeqCst), 1);
        assert!(service.in_manifest("New Game") && !service.in_manifest("Old Game"));
        service.games_with_saves();
        assert_eq!(downloads.load(Ordering::SeqCst), 1, "not again within a day");

        std::fs::remove_file(data.join("manifest.yaml")).unwrap();
        let first = Ludusavi::open(&data, Download::WhenMissing).unwrap();
        assert!(
            first.in_manifest("New Game"),
            "without one there is no way around it"
        );
    })
    .await
    .unwrap();
}
