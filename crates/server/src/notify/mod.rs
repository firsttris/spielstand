//! Tells the person, on their phone or through a webhook, what needs them while no page is open.
//!
//! It looks at what is the case, not at events: every round compares what needs the person with
//! what they were told (`notices`). So nothing is told twice, a restart loses nothing, and a
//! message that did not arrive goes out again with the next round.

mod message;
mod send;
mod target;

use std::{collections::BTreeMap, time::Duration};

use chrono::{DateTime, TimeDelta, Utc};
use spielstand_protocol::{ErrorCode, NotifyStatus, NotifyTarget};

use crate::{
    alerts,
    app::AppState,
    db,
    error::{ApiResult, AppError},
    queries,
};
use message::{Message, Notice};

const EVERY: Duration = Duration::from_secs(60);
/// A mirror that fails is tried again after ten minutes, and most often it is only the network.
const MIRROR_GRACE: TimeDelta = TimeDelta::hours(1);
/// Longer than a holiday, short enough that the saves on the PC are not forgotten.
const ABSENT_AFTER: TimeDelta = TimeDelta::days(21);

/// What needs the person now, by a key that is the same as long as it is the same thing.
async fn current(state: &AppState, now: DateTime<Utc>) -> anyhow::Result<BTreeMap<String, Notice>> {
    let titles = queries::titles(state).await?;
    let title = |game: &str| titles.get(game).cloned().unwrap_or_else(|| game.to_string());
    let conflicts: Vec<(String, String)> =
        sqlx::query_as("SELECT game, MIN(created_at) FROM conflicts WHERE resolved_at IS NULL GROUP BY game")
            .fetch_all(&state.db)
            .await?;
    let conflicts = conflicts.into_iter().map(|(game, since)| {
        let title = title(&game);
        (
            format!("conflict:{game}:{since}"),
            Notice::Conflict { game, title },
        )
    });
    let overwritten = alerts::open(state, None).await?.into_iter().map(|a| {
        let notice = Notice::Overwritten {
            title: title(&a.game),
            game: a.game,
            device: a.device_name,
        };
        (format!("overwritten:{}", a.id), notice)
    });
    let absent = queries::devices(state).await?.into_iter().filter_map(|d| {
        let last_seen = d.last_seen.filter(|_| !d.online)?;
        let away = now - last_seen;
        let notice = Notice::DeviceAbsent {
            device: d.name,
            days: away.num_days(),
        };
        (away >= ABSENT_AFTER).then(|| (format!("absent:{}", d.id), notice))
    });
    let error = state.mirror_status.lock().unwrap().last_error.clone();
    let mirror = error.map(|error| (MIRROR.to_string(), Notice::MirrorFailing { error }));
    Ok(conflicts.chain(overwritten).chain(absent).chain(mirror).collect())
}

const MIRROR: &str = "mirror";

/// Right after a start nobody knows yet whether the mirror works: what was told about it stays.
fn mirror_unknown(state: &AppState) -> bool {
    let status = state.mirror_status.lock().unwrap();
    status.enabled && status.last_ok.is_none() && status.last_error.is_none()
}

/// Brings `notices` up to date with what is the case and returns the keys the person was not
/// told yet and that lasted long enough.
async fn untold(
    state: &AppState,
    current: &BTreeMap<String, Notice>,
    now: DateTime<Utc>,
) -> anyhow::Result<Vec<String>> {
    let keys: Vec<&String> = current.keys().collect();
    let keep = if mirror_unknown(state) { MIRROR } else { "" };
    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM notices WHERE key != ? AND key NOT IN (SELECT value FROM json_each(?))")
        .bind(keep)
        .bind(serde_json::to_string(&keys)?)
        .execute(&mut *tx)
        .await?;
    for key in keys {
        sqlx::query("INSERT OR IGNORE INTO notices (key, seen_at) VALUES (?, ?)")
            .bind(key)
            .bind(db::ts(now))
            .execute(&mut *tx)
            .await?;
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT key, seen_at FROM notices WHERE told_at IS NULL ORDER BY seen_at, key")
            .fetch_all(&mut *tx)
            .await?;
    tx.commit().await?;
    Ok(rows
        .into_iter()
        .filter(|(key, seen_at)| key != MIRROR || now - db::parse(seen_at) >= MIRROR_GRACE)
        .map(|(key, _)| key)
        .collect())
}

/// The page that settles it: the game's for one, the overview for several.
fn page(state: &AppState, notices: &[Notice]) -> Option<String> {
    let mut url = reqwest::Url::parse(state.settings.public_url.as_deref()?).ok()?;
    if let [notice] = notices
        && let Some(game) = notice.game()
    {
        url.path_segments_mut()
            .ok()?
            .pop_if_empty()
            .extend(["games", game]);
    }
    Some(url.into())
}

/// One round: tells everything new in one message. Returns how many things it told.
pub async fn check_once(
    state: &AppState,
    http: &reqwest::Client,
    now: DateTime<Utc>,
) -> anyhow::Result<usize> {
    let Some(target) = target::load(state).await? else {
        return Ok(0);
    };
    let mut current = current(state, now).await?;
    let keys = untold(state, &current, now).await?;
    let notices: Vec<Notice> = keys.iter().filter_map(|key| current.remove(key)).collect();
    if notices.is_empty() {
        return Ok(0);
    }
    let count = notices.len();
    let url = page(state, &notices);
    send::send(http, &target, &message::of(notices, target.given.language, url)).await?;
    sqlx::query("UPDATE notices SET told_at = ? WHERE key IN (SELECT value FROM json_each(?))")
        .bind(db::ts(now))
        .bind(serde_json::to_string(&keys)?)
        .execute(&state.db)
        .await?;
    Ok(count)
}

pub async fn run(state: AppState) {
    let http = send::client();
    loop {
        let error = check_once(&state, &http, Utc::now())
            .await
            .inspect_err(|e| tracing::warn!("notifications: {e:#}"))
            .err()
            .map(|e| format!("{e:#}"));
        *state.notify_error.lock().unwrap() = error;
        tokio::time::sleep(EVERY).await;
    }
}

pub async fn status(state: &AppState) -> anyhow::Result<NotifyStatus> {
    let target = target::load(state).await?;
    let last_error = state.notify_error.lock().unwrap().clone();
    Ok(NotifyStatus {
        kind: target.as_ref().map(|t| t.given.kind),
        host: target.as_ref().and_then(|t| t.url.host_str().map(str::to_string)),
        last_error: last_error.filter(|_| target.is_some()),
    })
}

/// Keeps the address once a first message arrived there.
pub async fn set_up(state: &AppState, given: NotifyTarget) -> ApiResult<()> {
    let target = target::check(given)?;
    let hello: Message = message::hello(target.given.language, page(state, &[]));
    send::send(&send::client(), &target, &hello).await.map_err(|e| {
        let detail = format!("{e:#}");
        AppError::refused_for(ErrorCode::NotifyFailed, "the test message did not arrive", detail)
    })?;
    *state.notify_error.lock().unwrap() = None;
    Ok(target::save(state, &target).await?)
}

/// Forgets the address and what was told: whoever turns it on again hears what is open then.
pub async fn turn_off(state: &AppState) -> anyhow::Result<()> {
    target::remove(state).await?;
    sqlx::query("DELETE FROM notices").execute(&state.db).await?;
    Ok(())
}
