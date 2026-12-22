//! The live connection to the server: says that this PC is here and what it plays, and hands on
//! what the server says. It works on nothing itself, so it answers and is answered all the
//! time, and a connection that only looks alive is noticed.

use std::time::Duration;

use futures::{Sink, SinkExt, Stream, StreamExt};
use spielstand_protocol::{AgentMessage, ServerMessage, paths};
use tokio::{sync::mpsc::UnboundedSender, time::Instant};
use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest};

use crate::client::Client;

/// How a connection is kept.
#[derive(Clone, Copy, Debug)]
pub struct Rhythm {
    pub ping: Duration,
    /// Nothing heard for this long, not even the answer to a ping: the connection is dead,
    /// whatever the system says (the PC was asleep, the Wi-Fi changed).
    pub silence: Duration,
}

fn ws_url(server: &str) -> String {
    let base = server
        .replacen("https://", "wss://", 1)
        .replacen("http://", "ws://", 1);
    format!("{base}{}", paths::WS)
}

/// The two directions of an open connection.
pub(crate) struct Line<T, R> {
    to: T,
    from: R,
}

async fn say<T>(to: &mut T, message: &AgentMessage, patience: Duration) -> anyhow::Result<()>
where
    T: Sink<Message, Error = tungstenite::Error> + Unpin,
{
    let text = serde_json::to_string(message)?;
    tokio::time::timeout(patience, to.send(Message::Text(text.into()))).await??;
    Ok(())
}

/// Opens a connection and says who this is and which game it plays right now. The server may
/// have missed when that began or ended.
pub(crate) async fn open(
    client: &Client,
    playing: Option<String>,
    rhythm: Rhythm,
) -> anyhow::Result<
    Line<
        impl Sink<Message, Error = tungstenite::Error> + Unpin + use<>,
        impl Stream<Item = tungstenite::Result<Message>> + Unpin + use<>,
    >,
> {
    let mut req = ws_url(client.server()).into_client_request()?;
    req.headers_mut()
        .insert("authorization", format!("Bearer {}", client.token()).parse()?);
    let (ws, _) = tokio::time::timeout(rhythm.silence, tokio_tungstenite::connect_async(req)).await??;
    let (mut to, from) = ws.split();
    let hello = AgentMessage::Hello {
        agent_version: env!("CARGO_PKG_VERSION").into(),
    };
    say(&mut to, &hello, rhythm.silence).await?;
    let presence = match playing {
        Some(game) => AgentMessage::Playing { game },
        None => AgentMessage::Stopped { game: String::new() },
    };
    say(&mut to, &presence, rhythm.silence).await?;
    Ok(Line { to, from })
}

/// Hands every message on until the connection ends or goes silent.
pub(crate) async fn listen<T, R>(
    mut line: Line<T, R>,
    messages: &UnboundedSender<ServerMessage>,
    rhythm: Rhythm,
) -> anyhow::Result<()>
where
    T: Sink<Message, Error = tungstenite::Error> + Unpin,
    R: Stream<Item = tungstenite::Result<Message>> + Unpin,
{
    let mut ping = tokio::time::interval(rhythm.ping);
    let mut heard = Instant::now();
    loop {
        tokio::select! {
            _ = ping.tick() => say(&mut line.to, &AgentMessage::Ping, rhythm.silence).await?,
            () = tokio::time::sleep_until(heard + rhythm.silence) => {
                anyhow::bail!("nothing heard from the server for {} s", rhythm.silence.as_secs())
            }
            incoming = line.from.next() => {
                let Some(message) = incoming else { return Ok(()) };
                heard = Instant::now();
                if let Message::Text(text) = message?
                    && let Ok(parsed) = serde_json::from_str::<ServerMessage>(&text)
                    && parsed != ServerMessage::Pong
                {
                    messages.send(parsed)?;
                }
            }
        }
    }
}
