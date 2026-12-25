//! Imported saves that two originals name the same way, and which sources an import takes.
#![cfg(unix)]

mod common;

use std::{collections::BTreeMap, os::unix::fs::PermissionsExt, path::Path};

use common::{TestServer, start, start_with};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_core::pack;
use spielstand_protocol::ImportReport;
use spielstand_server::{blobs, importer, versions};

const PREFIX: &str = "/home/t/Games/Demo/prefix/drive_c/users";

/// A folder as Ludusavi leaves it (`src/scan/layout.rs`, `IndividualMapping`): one full backup.
fn backup(root: &Path, files: &[(&str, &str)]) {
    let game = root.join("Demo");
    let mut mapping = String::from(
        "name: Demo\ndrives:\n  drive-0: \"\"\nbackups:\n  - name: \".\"\n    when: \
         \"2024-01-01T00:00:00Z\"\n    os: linux\n    files:\n",
    );
    for (path, content) in files {
        let at = game.join("drive-0").join(path.trim_start_matches('/'));
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, content).unwrap();
        mapping += &format!(
            "      {path}:\n        hash: x\n        size: {}\n",
            content.len()
        );
    }
    mapping += "    children: []\n";
    std::fs::write(game.join("mapping.yaml"), mapping).unwrap();
}

/// What the import says, and the files and prefix of the version it made.
async fn import(files: &[(&str, &str)]) -> (ImportReport, BTreeMap<String, String>, Option<String>) {
    let (s, dir) = (start().await, tempfile::tempdir().unwrap());
    backup(dir.path(), files);
    let report = importer::import_dir(&s.state, dir.path()).await.unwrap();
    let id: Option<(String,)> = sqlx::query_as("SELECT id FROM versions")
        .fetch_optional(&s.state.db)
        .await
        .unwrap();
    let Some((id,)) = id else {
        return (report, BTreeMap::new(), None);
    };
    let meta = versions::meta(&s.state.db, &id).await.unwrap().unwrap();
    let package = blobs::path(&s.state.settings.blobs_dir(), &meta.blob_sha256);
    pack::validate(&package, &meta.files, 1 << 20).unwrap();
    let found = pack::unpack(&package, &meta.files).unwrap();
    let text = |(path, bytes)| (path, String::from_utf8(bytes).unwrap());
    (report, found.into_iter().map(text).collect(), meta.prefix)
}

fn files<const N: usize>(list: [(&str, &str); N]) -> BTreeMap<String, String> {
    list.map(|(path, content)| (path.to_string(), content.to_string()))
        .into()
}

#[tokio::test]
async fn of_two_profiles_the_one_a_load_writes_to_is_imported() {
    let (report, found, _) = import(&[
        (&format!("{PREFIX}/anna/AppData/s.sav"), "other"),
        (&format!("{PREFIX}/anna/AppData/only.sav"), "only here"),
        (&format!("{PREFIX}/steamuser/AppData/s.sav"), "main"),
    ])
    .await;
    assert_eq!(report.versions, 1);
    assert_eq!(
        found,
        files([
            ("<prefix>/drive_c/users/<user>/AppData/only.sav", "only here"),
            ("<prefix>/drive_c/users/<user>/AppData/s.sav", "main"),
        ])
    );
    // It is said, as the person may look for the other one.
    assert!(report.errors.len() == 1 && report.errors[0].contains("anna/AppData/s.sav"));
}

#[tokio::test]
async fn the_same_save_found_twice_counts_once() {
    let (report, found, _) = import(&[
        (&format!("{PREFIX}/steamuser/s.sav"), "same"),
        (&format!("{PREFIX}/t/s.sav"), "same"),
        ("/home/t/.config/Demo/x", "home"),
        ("/var/home/t/.config/Demo/x", "home"),
    ])
    .await;
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(
        found,
        files([
            ("<home>/.config/Demo/x", "home"),
            ("<prefix>/drive_c/users/<user>/s.sav", "same"),
        ])
    );
}

/// As on a PC (`agent/src/disk.rs`): the prefix with most saves is the game's, another one is a
/// folder like any other.
#[tokio::test]
async fn saves_in_a_second_prefix_keep_their_place() {
    let (report, found, prefix) = import(&[
        ("/home/t/Games/A/drive_c/users/steamuser/a.sav", "old"),
        (&format!("{PREFIX}/steamuser/a.sav"), "new"),
        (&format!("{PREFIX}/steamuser/b.sav"), "b"),
    ])
    .await;
    assert!(report.errors.is_empty(), "{:?}", report.errors);
    assert_eq!(prefix.as_deref(), Some("<home>/Games/Demo/prefix"));
    assert_eq!(
        found,
        files([
            ("<home>/Games/A/drive_c/users/steamuser/a.sav", "old"),
            ("<prefix>/drive_c/users/<user>/a.sav", "new"),
            ("<prefix>/drive_c/users/<user>/b.sav", "b"),
        ])
    );
}

#[tokio::test]
async fn saves_of_two_people_are_a_question_and_no_version() {
    for pair in [
        ["/home/anna/.config/Demo/s", "/home/bert/.config/Demo/s"].map(String::from),
        ["anna", "bert"].map(|user| format!("{PREFIX}/{user}/s")),
    ] {
        let (report, found, _) = import(&[(&pair[0], "hers"), (&pair[1], "his")]).await;
        assert_eq!((report.versions, found.len()), (0, 0));
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
        let named = pair.iter().all(|path| report.errors[0].contains(path.as_str()));
        assert!(named, "{:?}", report.errors);
    }
}

/// A stand-in for rclone that knows the remote `drive`, notes what it is asked for and copies
/// nothing.
async fn with_rclone(dir: &Path) -> TestServer {
    let bin = dir.join("rclone");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = listremotes ]; then echo drive:; echo 'my drive:'; exit; fi\n\
         for a in \"$@\"; do echo \"$a\"; done >> '{}'\n",
        dir.join("asked").display()
    );
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    start_with(|settings| settings.rclone = bin.to_string_lossy().into()).await
}

async fn ask(s: &TestServer, source: &str) -> (u16, Value) {
    let req = s
        .admin(Method::POST, "/api/import")
        .json(&json!({ "source": source }));
    let res = req.send().await.unwrap();
    (res.status().as_u16(), res.json().await.unwrap())
}

/// rclone's connection strings (<https://rclone.org/docs/#connection-strings>) name a server or a
/// program to start; only what the owner of the server set up is taken.
#[tokio::test]
async fn only_a_remote_that_is_set_up_is_imported_from() {
    let dir = tempfile::tempdir().unwrap();
    let s = with_rclone(dir.path()).await;
    for source in [
        ":sftp,ssh='touch /tmp/x':folder",
        ":local:/etc",
        "drive,root_folder_id=x:folder",
        "other:folder",
        "--config=x:y",
        "-v:",
    ] {
        let (status, body) = ask(&s, source).await;
        assert_eq!((status, &body["code"]), (400, &json!("importSourceUnknown")));
        assert_eq!(body["detail"], source);
    }
    let asked = || std::fs::read_to_string(dir.path().join("asked")).unwrap_or_default();
    assert_eq!(asked(), "");
    for source in ["drive:back:ups", "my drive:"] {
        assert_eq!(ask(&s, source).await.0, 200);
        let seen = asked();
        assert!(seen.contains(&format!("copy\n--\n{source}\n/")), "{seen}");
    }
}
