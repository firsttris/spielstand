//! The Spielstand server: the one place that knows the current state (head) of every game.

pub mod alerts;
pub mod app;
pub mod auth;
pub mod blobs;
pub mod conflicts;
pub mod covers;
pub mod custom_games;
pub mod db;
pub mod devices;
pub mod error;
pub mod framing;
pub mod gc;
pub mod hidden;
pub mod home_paths;
pub mod hub;
pub mod importer;
pub mod keep_both;
pub mod known;
pub mod leftovers;
pub mod mirror;
pub mod modes;
pub mod notify;
mod placement;
pub mod presence;
pub mod queries;
pub mod reports;
pub mod routes;
pub mod same_saves;
pub mod settings;
pub mod switch_titles;
pub mod throttle;
pub mod trash;
mod upload_validation;
pub mod versions;

pub use app::{AppState, router};
pub use settings::Settings;

/// Runs the HTTP server with its background jobs until the process ends.
pub async fn serve(settings: Settings) -> anyhow::Result<()> {
    let listen = settings.listen.clone();
    let state = AppState::open(settings).await?;
    tokio::spawn(mirror::run(state.clone()));
    tokio::spawn(gc::run(state.clone()));
    tokio::spawn(switch_titles::run(state.clone()));
    tokio::spawn(covers::run(state.clone()));
    tokio::spawn(notify::run(state.clone()));
    let listener = tokio::net::TcpListener::bind(&listen).await?;
    tracing::info!("Spielstand server {} on {listen}", env!("CARGO_PKG_VERSION"));
    let app = router(state).into_make_service_with_connect_info::<std::net::SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

pub(crate) async fn shutdown() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
        tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}
