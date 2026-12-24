//! What waits for its upload: one version that does not arrive holds up nothing but its own game,
//! and no transfer hangs.

mod common;

use std::{
    collections::BTreeMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use common::{
    Pc, Server,
    front::{Fault, Front},
    pc, pc_with, server, server_contents,
};
use spielstand_agent::{
    Mode, Outcome,
    client::{Client, Patience},
    engine::FakeScanner,
    settings::Sources,
};
use spielstand_core::portable::Anchors;
use spielstand_protocol::paths;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const A: &str = "Celeste";
const B: &str = "Hades";

async fn two_games(s: &Server) -> Pc {
    pc_with(s, "desktop", |home| {
        let games = [A, B].map(|g| (g.to_string(), vec![home.join(g)]));
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: BTreeMap::from(games),
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await
}

fn write(pc: &Pc, game: &str, content: &str) -> PathBuf {
    let file = pc.home.join(game).join("slot.sav");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, content).unwrap();
    file
}

/// Both games were played without the server, `A` first and twice.
async fn played_away(s: &Server) -> Pc {
    let desktop = two_games(s).await;
    let away = desktop.offline();
    for (game, content) in [(A, "a1"), (A, "a2"), (B, "b1")] {
        write(&desktop, game, content);
        assert_eq!(away.after_session(game, 60).await.unwrap(), Outcome::Offline);
    }
    desktop
}

fn waiting(pending: &[spielstand_agent::store::Pending]) -> Vec<&str> {
    pending.iter().map(|p| p.meta.game.as_str()).collect()
}

/// A folder in the package's place: it cannot be read, but it is not gone either.
#[tokio::test]
async fn an_unreadable_package_holds_up_only_its_own_game() {
    let s = server().await;
    let desktop = played_away(&s).await;
    let first = desktop.agent.store.pending().await.unwrap().remove(0);
    let aside = first.blob.with_extension("aside");
    std::fs::rename(&first.blob, &aside).unwrap();
    std::fs::create_dir(&first.blob).unwrap();

    assert!(desktop.agent.flush().await.is_err(), "it says so");
    assert_eq!(server_contents(&s, B).await, ["b1"]);
    assert!(server_contents(&s, A).await.is_empty(), "a2 waits for its parent");
    let pending = desktop.agent.store.pending().await.unwrap();
    assert_eq!(waiting(&pending), [A, A]);

    std::fs::remove_dir(&first.blob).unwrap();
    std::fs::rename(&aside, &first.blob).unwrap();
    assert_eq!(desktop.agent.flush().await.unwrap().len(), 2);
    assert_eq!(server_contents(&s, A).await, ["a1", "a2"]);
    assert_eq!(s.game(A).await["conflict"], false);
}

/// The database kept the row, the disk not the file (a power cut).
#[tokio::test]
async fn a_version_whose_package_is_gone_is_packed_again_and_holds_up_nothing() {
    let s = server().await;
    let desktop = played_away(&s).await;
    for p in desktop.agent.store.pending().await.unwrap() {
        if p.meta.game == A {
            std::fs::remove_file(&p.blob).unwrap();
        }
    }
    desktop.agent.flush().await.unwrap();
    assert_eq!(server_contents(&s, B).await, ["b1"]);
    assert_eq!(desktop.agent.store.pending_count().await.unwrap(), 0);

    let outcome = desktop.agent.sync_game(A, Mode::Background).await.unwrap();
    assert_eq!(outcome, Outcome::Uploaded);
    assert_eq!(server_contents(&s, A).await, ["a2"], "what the disk still held");
    assert_eq!(s.game(A).await["conflict"], false);
}

#[tokio::test]
async fn a_game_syncs_while_another_ones_upload_fails() {
    let s = server().await;
    let desktop = played_away(&s).await;
    let first = desktop.agent.store.pending().await.unwrap().remove(0);
    std::fs::rename(&first.blob, first.blob.with_extension("aside")).unwrap();
    std::fs::create_dir(&first.blob).unwrap();
    write(&desktop, B, "b2");
    assert_eq!(
        desktop.agent.after_session(B, 60).await.unwrap(),
        Outcome::Uploaded
    );
    assert_eq!(
        desktop.agent.sync_game(B, Mode::Background).await.unwrap(),
        Outcome::UpToDate
    );
}

fn hasty(client: &Client) -> Client {
    let mut client = client.clone();
    client.patience = Patience {
        idle: Duration::from_millis(300),
        sending: Duration::from_millis(300),
        answer: Duration::from_millis(600),
    };
    client
}

#[tokio::test]
async fn an_upload_ends_when_the_server_goes_silent() {
    let s = server().await;
    let mut desktop = played_away(&s).await;
    Front::of(&s, paths::VERSIONS, Fault::Silent)
        .await
        .between(&mut desktop);
    desktop.agent.client = hasty(&desktop.agent.client);
    let started = Instant::now();
    assert!(desktop.agent.flush().await.is_err());
    assert!(started.elapsed() < Duration::from_secs(5), "one try per game");
    assert_eq!(desktop.agent.store.pending_count().await.unwrap(), 3);
}

/// A line that takes a few bytes at a time, and one that gives as few.
async fn slow_line(target: &str) -> String {
    let target = target.trim_start_matches("http://").to_string();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((inbound, _)) = listener.accept().await {
            let outbound = tokio::net::TcpStream::connect(&target).await.unwrap();
            let (from_agent, to_agent) = inbound.into_split();
            let (from_server, to_server) = outbound.into_split();
            tokio::spawn(drip(from_agent, to_server));
            tokio::spawn(drip(from_server, to_agent));
        }
    });
    url
}

async fn drip(mut from: impl AsyncReadExt + Unpin, mut to: impl AsyncWriteExt + Unpin) {
    let mut part = vec![0; 100 * 1024];
    while let Ok(n) = from.read(&mut part).await {
        if n == 0 || to.write_all(&part[..n]).await.is_err() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
}

/// Bytes that do not compress.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    })
    .flatten()
    .take(len)
    .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_transfer_takes_the_time_it_needs() {
    let s = server().await;
    let mut desktop = two_games(&s).await;
    let mut client = hasty(&Client::new(
        &slow_line(&s.url).await,
        desktop.agent.client.token(),
    ));
    // The system takes in a few megabytes at once before the line is felt.
    client.patience.answer = Duration::from_secs(20);
    desktop.agent.client = client;
    let save = noise(3 * 1024 * 1024);
    std::fs::write(write(&desktop, A, ""), &save).unwrap();
    let started = Instant::now();
    assert_eq!(
        desktop.agent.after_session(A, 60).await.unwrap(),
        Outcome::Uploaded
    );
    let version = s.game(A).await["head"].as_str().unwrap().to_string();
    let there = desktop.home.join("downloaded");
    desktop.agent.client.download(&version, &there).await.unwrap();
    assert!(there.metadata().unwrap().len() > save.len() as u64 / 2);
    assert!(started.elapsed() > desktop.agent.client.patience.idle * 4);
}

#[tokio::test]
async fn a_download_cut_off_leaves_no_part_behind() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    desktop.write_save("v1");
    desktop.agent.after_session(common::GAME, 60).await.unwrap();
    let version = s.game(common::GAME).await["head"].as_str().unwrap().to_string();
    // Announces more than it sends, then nothing.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let (mut line, _) = listener.accept().await.unwrap();
        let mut request = [0; 4096];
        let _ = line.read(&mut request).await;
        line.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\nstart")
            .await
            .unwrap();
        std::future::pending::<()>().await;
    });
    let target = desktop.home.join("cache/v.tar.zst");
    let client = hasty(&Client::new(&url, "token"));
    assert!(client.download(&version, &target).await.is_err());
    assert_eq!(std::fs::read_dir(target.parent().unwrap()).unwrap().count(), 0);
}

/// The server's disk is full: the version waits, and is not packed again as if it were damaged.
#[tokio::test]
async fn a_server_that_cannot_store_an_upload_gets_it_again() {
    let s = server().await;
    let desktop = played_away(&s).await;
    let (tmp, waited) = (
        s.state.settings.tmp_dir(),
        desktop.agent.store.pending().await.unwrap(),
    );
    std::fs::remove_dir_all(&tmp).unwrap();
    std::fs::write(&tmp, "in the way").unwrap();
    assert!(desktop.agent.flush().await.is_err());
    let ids = |pending: &[spielstand_agent::store::Pending]| -> Vec<String> {
        pending.iter().map(|p| p.meta.id.clone()).collect()
    };
    assert_eq!(ids(&desktop.agent.store.pending().await.unwrap()), ids(&waited));
    std::fs::remove_file(&tmp).unwrap();
    assert_eq!(desktop.agent.flush().await.unwrap().len(), 3);
    assert_eq!(server_contents(&s, A).await, ["a1", "a2"]);
}
