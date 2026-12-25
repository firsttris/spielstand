//! A disk that is full while a package is downloaded is an error, never a package cut off.
#![cfg(unix)]

use axum::{Router, body::Body, routing::get};
use spielstand_agent::client::Client;

const NAME: &str = "a_download_onto_a_full_disk_fails";
const LIMITED: &str = "SPIELSTAND_TEST_FILE_LIMIT";

/// Runs itself again where no file may grow past 32 KiB (`ulimit -f` counts 512 bytes): the write
/// fails as on a full disk, without needing one. One byte more, so that only the last write does,
/// the one nothing waits for.
#[tokio::test]
async fn a_download_onto_a_full_disk_fails() {
    if std::env::var_os(LIMITED).is_none() {
        let again = std::process::Command::new("sh")
            .args(["-c", r#"trap '' XFSZ; ulimit -f 64; exec "$0" --exact "$1""#])
            .arg(std::env::current_exe().unwrap())
            .arg(NAME)
            .env(LIMITED, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&again.stdout);
        assert!(again.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let package = || async { Body::from(vec![7; 64 * 512 + 1]) };
    let app = Router::new().route("/api/agent/versions/{id}/blob", get(package));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("package");
    let done = Client::new(&url, "token").download("v", &target).await;
    let stored = std::fs::metadata(&target).map(|m| m.len());
    assert!(done.is_err(), "taken as whole: {stored:?}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
