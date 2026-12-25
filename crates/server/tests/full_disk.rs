//! A disk that is full is an error, never a package that is quietly cut off.
#![cfg(unix)]

use axum::body::{Body, Bytes};
use spielstand_server::{error::AppError, framing};

const NAME: &str = "a_full_disk_is_no_fault_of_the_upload";
const LIMITED: &str = "SPIELSTAND_TEST_FILE_LIMIT";

/// Runs itself again where no file may grow past 32 KiB (`ulimit -f` counts 512 bytes): the write
/// fails as on a full disk, without needing one. Only the last write does, the one nothing waits for.
#[tokio::test]
async fn a_full_disk_is_no_fault_of_the_upload() {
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
    let dir = tempfile::tempdir().unwrap();
    let mut first = framing::encode_prefix(b"{}");
    first.extend([7; 1000]);
    let chunks = [first, vec![7; 100_000]].map(|c| Ok::<_, std::io::Error>(Bytes::from(c)));
    let body = Body::from_stream(futures::stream::iter(chunks));
    match framing::receive(dir.path(), body, 1 << 30).await {
        // Answered with 500: the agent keeps the package and sends it again.
        Err(AppError::Internal(_)) => {}
        Err(other) => panic!("{other:?}"),
        Ok((_, received)) => panic!(
            "{} of {} bytes were stored",
            std::fs::metadata(&received.tmp).unwrap().len(),
            received.size
        ),
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
