//! PCs with a game in a Wine prefix, with the real command line, and versions as an older agent made
//! them.

use spielstand_core::pack::{self, Source};

use spielstand_agent::{engine::FakeScanner, settings::Sources};

use super::{GAME, Pc, cli::Cli, make_prefix};

pub const MANIFEST: &str = "Hades:\n  files:\n    <winDocuments>/My Games/Hades:\n      tags: [save]\n";
pub const NATIVE_TOO: &str = "Hades:\n  files:\n    <home>/Documents/My Games/Hades:\n      tags: [save]\n    \
                          <winDocuments>/My Games/Hades:\n      tags: [save]\n";
pub const AT_HOME: &str = "Documents/My Games/Hades";
pub const PROTON: &str = "Games/Proton/pfx/drive_c/users/steamuser/Documents/My Games/Hades";
pub const PREFIX: &str = "Games/Hades/pfx";
pub const HADES: &str = "Hades";

/// Sets the folders every PC looks for games in.
pub async fn look_in_games(s: &super::Server) {
    let get = s
        .admin(reqwest::Method::GET, "/api/devices")
        .send()
        .await
        .unwrap();
    let devices: serde_json::Value = get.json().await.unwrap();
    for device in devices.as_array().unwrap() {
        let path = format!("/api/devices/{}/settings", device["id"].as_str().unwrap());
        let put = s.admin(reqwest::Method::PUT, &path);
        let put = put.json(&serde_json::json!({ "gameFolders": ["~/Games"] }));
        assert!(put.send().await.unwrap().status().is_success());
    }
}

/// A PC with a prefix of Proton, and with `linked` one of plain Wine as well. With `moved`
/// the home's documents are a link to another disk.
pub async fn two_place_pc(s: &super::Server, name: &str, manifest: &str, linked: bool, moved: bool) -> Cli {
    let pc = Cli::named(s, name, manifest).await;
    make_prefix(&pc.home.join("Games/Proton/pfx"), &["steamuser"]);
    if moved {
        std::fs::create_dir_all(pc.root.join("disk/docs")).unwrap();
        std::os::unix::fs::symlink(pc.root.join("disk/docs"), pc.home.join("Documents")).unwrap();
    }
    std::fs::create_dir_all(pc.home.join("Documents")).unwrap();
    if linked {
        make_prefix(&pc.home.join("Games/Plain/pfx"), &["tristan"]);
        let link = pc.home.join("Games/Plain/pfx/drive_c/users/tristan/Documents");
        std::os::unix::fs::symlink(pc.home.join("Documents"), link).unwrap();
    }
    look_in_games(s).await;
    assert!(pc.run(&["games"]).await.ok);
    pc
}

pub async fn synced(pc: &Cli) {
    let ran = pc.run(&["sync", HADES]).await;
    assert!(ran.ok, "{} {}", ran.stdout, ran.stderr);
}

pub async fn wine_pc(s: &super::Server, name: &str, users: &[&str]) -> Cli {
    let pc = Cli::named(s, name, MANIFEST).await;
    make_prefix(&pc.home.join(PREFIX), users);
    look_in_games(s).await;
    // Fetches these settings, which `sync` leaves to the service.
    assert!(pc.run(&["games"]).await.ok);
    pc
}

pub fn documents(user: &str) -> String {
    format!("{PREFIX}/drive_c/users/{user}/Documents")
}

/// The documents of the prefix of [`super::pc_in_prefix`].
pub const DOCUMENTS: &str = "pfx/drive_c/users/steamuser/Documents";

/// As plain Wine sets a profile up: its documents are the folder `name` of the home.
pub fn link_documents(pc: &Pc, name: &str) {
    let inside = pc.home.join(DOCUMENTS);
    std::fs::rename(&inside, pc.home.join(name)).unwrap();
    std::os::unix::fs::symlink(pc.home.join(name), inside).unwrap();
}

/// Makes what is on the disk of `pc` a version whose files are below `folder`, as an agent up to
/// 0.3.23 did, and forgets what only a newer one notes. It waits for its upload.
pub async fn back_up_as_before(pc: &Pc, folder: &str) -> String {
    let source = |name: String| Source {
        portable: format!("{folder}/{name}"),
        path: pc.save_file().with_file_name(name),
    };
    record_as_before(pc, pc.read_slots().into_keys().map(source).collect()).await
}

/// The same with these files, under these names.
pub async fn record_as_before(pc: &Pc, sources: Vec<Source>) -> String {
    let in_prefix = sources.iter().any(|s| s.portable.starts_with("<prefix>/"));
    let id = spielstand_core::new_version_id(chrono::Utc::now());
    let blob = pc.home.with_file_name(&id);
    let packed = pack::pack(&sources, &blob).unwrap();
    let meta = spielstand_protocol::VersionMeta {
        id: id.clone(),
        game: GAME.into(),
        parent: pc.agent.store.base(GAME).await.unwrap().map(|b| b.version),
        device: pc.agent.config.device_id.clone(),
        created_at: chrono::Utc::now(),
        trigger: spielstand_protocol::Trigger::Session,
        session_seconds: Some(60),
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: in_prefix.then(|| "<home>/pfx".into()),
        title: None,
        merged_from: None,
    };
    pc.agent.store.record(&meta, &blob).await.unwrap();
    forget_names(pc).await;
    id
}

pub async fn forget_names(pc: &Pc) {
    let db = format!("sqlite://{}", pc.agent.dirs.db().display());
    let db = sqlx::SqlitePool::connect(&db).await.unwrap();
    sqlx::query("DELETE FROM file_names").execute(&db).await.unwrap();
}

const TWO_PLACES: [&str; 2] = [
    "Documents/EldenRing",
    "pfx/drive_c/users/steamuser/Documents/EldenRing",
];

/// A PC with a native version of the game, which saves in the home's documents, and the Windows
/// version in a prefix with documents of its own. With `plain` the native one is a Windows version as
/// well, in a prefix that plain Wine made, and found through its link.
pub async fn pc_with_two_places(s: &super::Server, name: &str, plain: bool) -> Pc {
    let [at_home, in_prefix] = TWO_PLACES;
    let pc = super::pc_with(s, name, |home| {
        make_prefix(&home.join("pfx"), &["steamuser"]);
        for place in TWO_PLACES {
            std::fs::create_dir_all(home.join(place)).unwrap();
        }
        let users = home.join("plain/drive_c/users/tristan");
        if plain {
            make_prefix(&home.join("plain"), &["tristan"]);
            std::os::unix::fs::symlink(home.join("Documents"), users.join("Documents")).unwrap();
        }
        let found = if plain {
            users.join(at_home)
        } else {
            home.join(at_home)
        };
        let scanner = FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                ..Default::default()
            },
            games: [(GAME.to_string(), vec![found, home.join(in_prefix)])].into(),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await;
    Pc {
        saves: at_home.into(),
        second: Some(in_prefix.into()),
        ..pc
    }
}

/// The first `slots` saves of [`pc_with_two_places`] as an agent up to 0.3.23 backed them up.
pub async fn back_up_two_places_as_before(pc: &Pc, slots: usize) -> String {
    let names = [
        "<home>/Documents/EldenRing/ER0000.sl2",
        "<prefix>/drive_c/users/<user>/Documents/EldenRing/ER0000.sl2",
    ];
    let source = |(slot, name): (usize, &str)| Source {
        portable: name.into(),
        path: pc.slot_file(slot),
    };
    record_as_before(
        pc,
        names.into_iter().enumerate().take(slots).map(source).collect(),
    )
    .await
}

/// The name in [`Pc::read_slots`] of the file `portable` of a version.
pub fn slot_name(portable: &str) -> String {
    let name = portable.rsplit('/').next().unwrap();
    let is_second = portable == format!("<prefix>/drive_c/users/<user>/{}/{name}", TWO_PLACES[0]);
    match is_second {
        true => name.replace("ER0000", "ER0001"),
        false => name.to_string(),
    }
}
