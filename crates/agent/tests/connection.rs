//! The live connection: noticed when it is dead, never held up by the work it brings, and the
//! server always knows what is played.

mod common;

use std::{sync::Arc, time::Duration};

use common::{GAME, Pc, pc, pc_with, server};
use futures::{SinkExt, StreamExt};
use spielstand_agent::{
    client::Client,
    connection::Rhythm,
    daemon::{Timings, run_with},
    running,
};
use spielstand_protocol::AgentMessage;
use tokio::{net::TcpListener, sync::mpsc, task::JoinHandle};
use tokio_tungstenite::tungstenite::Message;

fn start(pc: &Pc) -> JoinHandle<()> {
    let agent = pc.agent.clone();
    let hour = Duration::from_secs(3600);
    let timings = Timings {
        catch_up: hour,
        full_scan: hour,
        process_poll: hour,
        reconnect_min: Duration::from_millis(50),
        reconnect_max: Duration::from_millis(100),
        connection: Rhythm {
            ping: Duration::from_millis(100),
            silence: Duration::from_millis(600),
        },
        ..Timings::default()
    };
    tokio::spawn(async move {
        let _ = run_with(agent, timings).await;
    })
}

/// Takes live connections; what each said, with its number. The first `mute` of them never say
/// anything back, like a line whose other end is gone.
async fn listener(mute: usize) -> (String, mpsc::UnboundedReceiver<(usize, AgentMessage)>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (heard, said) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut n = 0;
        while let Ok((stream, _)) = listener.accept().await {
            // The other requests are no live connections: they fail.
            let Ok(ws) = tokio_tungstenite::accept_async(stream).await else {
                continue;
            };
            n += 1;
            let (heard, number) = (heard.clone(), n);
            tokio::spawn(async move {
                let (mut to, mut from) = ws.split();
                while let Some(Ok(Message::Text(text))) = from.next().await {
                    let message: AgentMessage = serde_json::from_str(&text).unwrap();
                    if message == AgentMessage::Ping && number > mute {
                        let _ = to.send(Message::Text(r#"{"type":"pong"}"#.into())).await;
                    }
                    let _ = heard.send((number, message));
                }
            });
        }
    });
    (url, said)
}

async fn next(said: &mut mpsc::UnboundedReceiver<(usize, AgentMessage)>) -> (usize, AgentMessage) {
    tokio::time::timeout(Duration::from_secs(5), said.recv())
        .await
        .expect("the agent says something")
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_that_went_silent_is_replaced_and_one_that_answers_is_kept() {
    let s = server().await;
    let mut deck = pc(&s, "deck", false).await;
    let (url, mut said) = listener(1).await;
    deck.agent.client = Client::new(&url, deck.agent.client.token());
    let _marker = running::lock(&deck.agent.dirs, GAME).unwrap();
    let daemon = start(&deck);
    for connection in [1, 2] {
        let hello = loop {
            let (n, message) = next(&mut said).await;
            if n == connection {
                break message;
            }
            assert_eq!(message, AgentMessage::Ping);
        };
        assert!(matches!(hello, AgentMessage::Hello { .. }));
        // Also after a reconnect: the server may have restarted meanwhile.
        let playing = AgentMessage::Playing { game: GAME.into() };
        assert_eq!(next(&mut said).await, (connection, playing));
    }
    let until = tokio::time::Instant::now() + Duration::from_millis(1500);
    while let Ok(Some(heard)) = tokio::time::timeout_at(until, said.recv()).await {
        assert_eq!(heard, (2, AgentMessage::Ping), "the second one stays");
    }
    daemon.abort();
}

/// New settings make the agent look through the disk, which takes minutes and waits while a game
/// runs. Meanwhile it goes on doing what the server says.
#[tokio::test(flavor = "multi_thread")]
async fn looking_through_the_disk_after_new_settings_holds_up_nothing() {
    let s = server().await;
    let desktop = pc(&s, "desktop", false).await;
    let deck = pc_with(&s, "deck", |home| {
        let games = [(GAME.to_string(), vec![home.join(".local/share/EldenRing")])];
        let scanner = spielstand_agent::engine::FakeScanner {
            anchors: spielstand_core::portable::Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: games.into(),
            scan_time: Duration::from_secs(4),
            ..Default::default()
        };
        (scanner, Default::default())
    })
    .await;
    // Known already, so the look itself does not load it.
    desktop.write_save("v1");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    deck.agent
        .sync_game(GAME, spielstand_agent::Mode::Background)
        .await
        .unwrap();
    std::fs::write(deck.agent.dirs.last_full_scan(), "").unwrap();
    let daemon = start(&deck);
    let online = Arc::new(s.state.hub.clone());
    let device = deck.agent.config.device_id.clone();
    until("the deck is online", || online.is_online(&device)).await;
    let res = s
        .admin(reqwest::Method::PUT, &format!("/api/devices/{device}/settings"))
        .json(&serde_json::json!({ "gameFolders": ["~/Games"] }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success(), "{}", res.text().await.unwrap());
    tokio::time::sleep(Duration::from_millis(300)).await;
    desktop.write_save("v2");
    desktop.agent.after_session(GAME, 60).await.unwrap();
    until("the pushed state", || deck.read_save().as_deref() == Some("v2")).await;
    assert!(online.is_online(&device));
    daemon.abort();
}

/// Up to two seconds: less than the look through the disk takes.
async fn until(what: &str, holds: impl Fn() -> bool) {
    for _ in 0..40 {
        if holds() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for: {what}");
}

/// A server that takes uploads and never answers them, and ends the first live connection right
/// away. Says how many live connections there were.
async fn deaf_to_uploads() -> (String, mpsc::UnboundedReceiver<usize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (counted, count) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut n = 0;
        while let Ok((stream, _)) = listener.accept().await {
            let mut start = [0; 32];
            stream.readable().await.unwrap();
            let read = stream.peek(&mut start).await.unwrap_or_default();
            let is_upload = String::from_utf8_lossy(&start[..read])
                .starts_with(&format!("POST {} ", spielstand_protocol::paths::VERSIONS));
            if is_upload {
                tokio::spawn(async move {
                    std::future::pending::<()>().await;
                    drop(stream);
                });
                continue;
            }
            let Ok(ws) = tokio_tungstenite::accept_async(stream).await else {
                continue;
            };
            n += 1;
            let _ = counted.send(n);
            if n > 1 {
                tokio::spawn(async move { ws.for_each(|_| std::future::ready(())).await });
            }
        }
    });
    (url, count)
}

/// While an upload is on its way for minutes, the server still reaches this PC.
#[tokio::test(flavor = "multi_thread")]
async fn a_stuck_upload_does_not_keep_the_agent_from_connecting_again() {
    let s = server().await;
    let mut deck = pc(&s, "deck", false).await;
    deck.write_save("played offline");
    deck.offline().after_session(GAME, 60).await.unwrap();
    let (url, mut connections) = deaf_to_uploads().await;
    deck.agent.client = Client::new(&url, deck.agent.client.token());
    let daemon = start(&deck);
    for n in [1, 2] {
        let connected = tokio::time::timeout(Duration::from_secs(5), connections.recv()).await;
        assert_eq!(connected, Ok(Some(n)), "connection {n}");
    }
    daemon.abort();
}
