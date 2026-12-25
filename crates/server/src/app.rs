use std::sync::{Arc, Mutex};

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{Extensions, HeaderMap, StatusCode, Version, header},
    middleware,
    response::{IntoResponse, Response},
};
use spielstand_protocol::MirrorStatus;
use tokio::sync::{Notify, Semaphore};
use tower_http::{
    compression::{
        CompressionLayer,
        predicate::{Predicate, SizeAbove},
    },
    trace::TraceLayer,
};

use crate::{
    covers::{self, Covers},
    db::Db,
    error::AppError,
    hub::Hub,
    routes,
    settings::Settings,
    switch_titles::SwitchTitles,
    throttle::Throttle,
};

/// Packages above this size are refused (saves are small; this guards the disk).
pub const MAX_PACKAGE: u64 = 4 * 1024 * 1024 * 1024;

/// Bodies that are read whole before they are used. Most requests are far below, and those from
/// people and PCs the server does not know yet carry only a password or a pairing code. An upload
/// is not among them: it is streamed to the disk up to `MAX_PACKAGE`.
const MAX_BODY: usize = 2 * 1024 * 1024;
pub const MAX_BODY_UNKNOWN: usize = 16 * 1024;
/// A device's report has an entry for every game of a library.
pub const MAX_REPORT: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub settings: Arc<Settings>,
    pub hub: Hub,
    /// Poked after every new version so the mirror copies it soon.
    pub mirror_wake: Arc<Notify>,
    pub mirror_status: Arc<Mutex<MirrorStatus>>,
    /// Why the last notification did not arrive.
    pub notify_error: Arc<Mutex<Option<String>>>,
    pub logins: Throttle,
    pub pairings: Throttle,
    pub switch_titles: SwitchTitles,
    pub covers: Covers,
    pub cover_runtime: Arc<covers::Runtime>,
    pub(crate) upload_validation: Arc<Semaphore>,
}

impl AppState {
    pub async fn open(settings: Settings) -> anyhow::Result<Self> {
        tokio::fs::create_dir_all(&settings.data_dir).await?;
        tokio::fs::create_dir_all(settings.blobs_dir()).await?;
        let db = crate::db::open(&settings.db_path()).await?;
        let mirror_status = MirrorStatus {
            enabled: settings.mirror.is_some(),
            remote: settings.mirror.clone(),
            pending: 0,
            last_ok: None,
            last_error: None,
        };
        let covers = Covers::new(std::sync::RwLock::new(
            covers::store::load(&settings.data_dir).await,
        ));
        Ok(Self {
            db,
            settings: Arc::new(settings),
            hub: Hub::default(),
            mirror_wake: Arc::new(Notify::new()),
            mirror_status: Arc::new(Mutex::new(mirror_status)),
            notify_error: Arc::default(),
            logins: Throttle::new(10, 40, std::time::Duration::from_secs(60)),
            pairings: Throttle::new(20, 80, std::time::Duration::from_secs(60)),
            switch_titles: SwitchTitles::default(),
            covers,
            cover_runtime: Arc::default(),
            upload_validation: Arc::new(Semaphore::new(2)),
        })
    }
}

/// Answers and the web UI's own files. Packages, the agent's binary and pictures go out as they
/// are: most are compressed already, and a package's length tells how far its download is.
fn is_text(_: StatusCode, _: Version, headers: &HeaderMap, _: &Extensions) -> bool {
    let kind = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    // Compressed, its messages would wait for each other.
    if kind.starts_with("text/event-stream") {
        return false;
    }
    [
        "application/json",
        "application/javascript",
        "image/svg+xml",
        "text/",
    ]
    .iter()
    .any(|text| kind.starts_with(text))
}

/// The refusal of a body over its limit in the API's error format; axum answers it as plain text.
async fn too_large_as_json(response: Response) -> Response {
    match response.status() {
        StatusCode::PAYLOAD_TOO_LARGE => AppError::TooLarge.into_response(),
        _ => response,
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .merge(routes::agent::router())
        .merge(routes::session::router())
        .merge(routes::ui::router())
        .merge(routes::settings::router())
        .merge(routes::password::router())
        .merge(routes::changes::router())
        .merge(routes::custom::router())
        .merge(routes::covers::router())
        .merge(routes::assets::router())
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::map_response(too_large_as_json))
        .layer(CompressionLayer::new().compress_when(SizeAbove::default().and(is_text)))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
