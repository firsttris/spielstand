//! A server filled with demo data, for the end-to-end tests and the screenshots.
//!
//! `cargo run -p spielstand-server --example demo` listens on `SPIELSTAND_LISTEN`
//! (default 127.0.0.1:8467) with the admin password `spielstand-demo`. Everything lives in a
//! temporary directory and is gone when the process ends.

mod client;
mod covers;
mod reports;
mod seed;
mod steamgriddb;
mod versions;

use spielstand_server::Settings;

use client::Demo;

/// The demo's Switch game: keyed by its title id, named as the emulator knows it.
const ZELDA: &str = "Switch 0100F2C0115B6000";
const ZELDA_NAME: &str = "The Legend of Zelda: Tears of the Kingdom";
/// The demo's custom game, proposed by the Steam Deck.
const PIXEL_QUEST: &str = "Pixel Quest";

pub const PASSWORD: &str = "spielstand-demo";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let listen = std::env::var("SPIELSTAND_LISTEN").unwrap_or_else(|_| "127.0.0.1:8467".into());
    let mirror = tmp.path().join("mirror");
    std::fs::create_dir_all(&mirror)?;
    let mut settings = Settings::for_tests(tmp.path().join("data"));
    settings.listen = listen.clone();
    settings.mirror = Some(mirror.display().to_string());
    settings.public_url = Some(format!("http://{listen}"));
    covers::write(&settings.data_dir)?;
    // Covers are fetched, but only from the stand-in; no SteamGridDB key until one is entered.
    let (steam, steamgriddb) = steamgriddb::serve().await?;
    settings.covers = true;
    settings.steam = steam;
    settings.steamgriddb = steamgriddb;
    let db_path = settings.db_path();
    tokio::spawn(spielstand_server::serve(settings));

    let url = format!("http://{listen}");
    let http = reqwest::Client::new();
    while http.get(format!("{url}/healthz")).send().await.is_err() {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let res = http
        .post(format!("{url}/api/setup"))
        .header("x-spielstand-csrf", "1")
        .json(&serde_json::json!({ "password": PASSWORD }))
        .send()
        .await?
        .error_for_status()?;
    let cookie = res.headers()["set-cookie"]
        .to_str()?
        .split(';')
        .next()
        .unwrap_or_default()
        .to_string();
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work)?;
    let demo = Demo {
        url,
        http,
        cookie,
        dir: work,
    };
    let _connections = demo.seed().await?;
    versions::trash_oldest(&db_path, "ELDEN RING").await?;
    println!("demo server ready on http://{listen} (password: {PASSWORD})");
    stopped().await;
    Ok(())
}

/// Ctrl-C, or SIGTERM from whatever started this (Playwright, CI).
async fn stopped() {
    let mut term =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = term.recv() => {}
    }
}
