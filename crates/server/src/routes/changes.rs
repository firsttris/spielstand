//! Tells an open page that something changed, so it asks again at once instead of every few
//! seconds (`web/src/lib/live.ts`). It never says what changed: the page asks the API for that.

use std::{collections::BTreeMap, convert::Infallible, time::Duration};

use axum::{
    Router,
    extract::State,
    response::{
        IntoResponse,
        sse::{Event, Sse},
    },
    routing::get,
};
use futures::{Stream, StreamExt, stream};
use spielstand_protocol::MirrorStatus;
use sqlx::{Connection, SqliteConnection};

use crate::{app::AppState, auth::Admin, covers::catalog::GameCover, error::ApiResult};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Looks without news after which a sign of life goes out; the page takes silence for a dead line.
const SIGN_AFTER: u32 = 20;

pub fn router() -> Router<AppState> {
    Router::new().route("/api/changes", get(changes))
}

/// What a page shows comes from the database, the live connections, the mirror's status and the
/// covers on the disk.
#[derive(PartialEq)]
struct Seen {
    /// `PRAGMA data_version` changes with every commit of another connection, so no place that
    /// writes has to think of the open pages.
    data: i64,
    online: Vec<String>,
    mirror: MirrorStatus,
    covers: (BTreeMap<u32, String>, BTreeMap<String, GameCover>),
}

struct Watch {
    state: AppState,
    /// Its own: the pragma speaks of the other connections' commits.
    db: SqliteConnection,
    seen: Option<Seen>,
}

impl Watch {
    async fn look(&mut self) -> anyhow::Result<Seen> {
        let covers = {
            let catalog = self.state.covers.read().unwrap();
            (catalog.files.clone(), catalog.games.clone())
        };
        Ok(Seen {
            data: sqlx::query_scalar("PRAGMA data_version")
                .fetch_one(&mut self.db)
                .await?,
            online: self.state.hub.online(),
            mirror: self.state.mirror_status.lock().unwrap().clone(),
            covers,
        })
    }
}

/// The next message, once there is one. `None` ends the stream; the page comes back.
async fn next(mut watch: Watch) -> Option<(Result<Event, Infallible>, Watch)> {
    // The first message goes out at once: with it the page knows that the line works.
    for _ in 0..SIGN_AFTER {
        let now = watch
            .look()
            .await
            .inspect_err(|e| tracing::warn!("changes for an open page: {e:#}"))
            .ok()?;
        if watch.seen.as_ref() != Some(&now) {
            watch.seen = Some(now);
            return Some((Ok(Event::default().data("changed")), watch));
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
    Some((Ok(Event::default().data("quiet")), watch))
}

fn messages(watch: Watch) -> impl Stream<Item = Result<Event, Infallible>> {
    // Between two messages there is a second even when everything changes at once. Without the end
    // at shutdown the server would wait for the open pages.
    stream::unfold((watch, false), async |(watch, later)| {
        if later {
            tokio::time::sleep(LOOK_EVERY).await;
        }
        next(watch).await.map(|(event, watch)| (event, (watch, true)))
    })
    .take_until(Box::pin(crate::shutdown()))
}

async fn changes(State(state): State<AppState>, _admin: Admin) -> ApiResult<impl IntoResponse> {
    let url = format!("sqlite://{}", state.settings.db_path().display());
    let watch = Watch {
        db: SqliteConnection::connect(&url).await?,
        state,
        seen: None,
    };
    // nginx would otherwise hold the messages back until it has a buffer full of them.
    Ok(([("x-accel-buffering", "no")], Sse::new(messages(watch))))
}
