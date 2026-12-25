//! Saves that another tool replaced with older ones. Both states are versions; the alert says
//! where the newer one went missing, so it can be put back with one click.

use spielstand_protocol::{Alert, EventKind, OverwriteReport};

use crate::{
    app::AppState,
    db,
    error::{ApiResult, AppError},
    known,
};

/// Refuses only a report that can never be right: the agent forgets it then, and with it the alert.
/// Any other failure it reports again.
pub async fn record(state: &AppState, device: &str, report: &OverwriteReport) -> ApiResult<()> {
    let refused = |why: &str| Err(AppError::BadRequest(why.into()));
    // Dropped on an error, the transaction leaves both where they are.
    let mut tx = state.db.begin_with("BEGIN IMMEDIATE").await?;
    for version in [&report.lost, &report.found] {
        // One can be in the trash: the server learns only now that the PC had it.
        if !known::keep(&mut tx, version).await? {
            return refused("unknown version");
        }
        let (game,): (String,) = sqlx::query_as("SELECT game FROM versions WHERE id = ?")
            .bind(version)
            .fetch_one(&mut *tx)
            .await?;
        if game != report.game {
            return refused("versions of another game");
        }
    }
    let new = open_one(&mut tx, device, &report.game, &report.lost, &report.found).await?;
    tx.commit().await?;
    if !new {
        return Ok(());
    }
    Ok(db::event(
        &state.db,
        Some(device),
        Some(&report.game),
        EventKind::Overwritten,
    )
    .await?)
}

/// Opens the alert unless it is open already; whether it is new.
pub async fn open_one(
    conn: &mut sqlx::SqliteConnection,
    device: &str,
    game: &str,
    lost: &str,
    found: &str,
) -> anyhow::Result<bool> {
    let done = sqlx::query(
        "INSERT INTO alerts (game, device, lost, found, created_at) SELECT ?1, ?2, ?3, ?4, ?5
         WHERE NOT EXISTS (SELECT 1 FROM alerts
             WHERE game = ?1 AND device = ?2 AND lost = ?3 AND dismissed_at IS NULL)",
    )
    .bind(game)
    .bind(device)
    .bind(lost)
    .bind(found)
    .bind(db::now())
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

type AlertRow = (
    i64,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

pub async fn open(state: &AppState, game: Option<&str>) -> anyhow::Result<Vec<Alert>> {
    let rows: Vec<AlertRow> = sqlx::query_as(
        "SELECT a.id, a.game, a.device, d.name, a.lost, a.found, a.created_at, v.created_at, g.head
         FROM alerts a JOIN devices d ON d.id = a.device LEFT JOIN versions v ON v.id = a.lost
         LEFT JOIN games g ON g.id = a.game
         WHERE a.dismissed_at IS NULL AND (? IS NULL OR a.game = ?) ORDER BY a.created_at DESC",
    )
    .bind(game)
    .bind(game)
    .fetch_all(&state.db)
    .await?;
    let mut conn = state.db.acquire().await?;
    let mut alerts = vec![];
    for (id, game, device_id, device_name, lost, found, created_at, lost_at, head) in rows {
        let (head_builds_on_lost, lost_builds_on_head) = match &head {
            Some(head) => (
                known::grew_from(&mut conn, head, &lost).await?,
                known::grew_from(&mut conn, &lost, head).await?,
            ),
            None => (false, true),
        };
        alerts.push(Alert {
            id,
            game,
            device_id,
            device_name,
            lost_version: lost,
            lost_at: db::parse_opt(lost_at),
            found_version: found,
            created_at: db::parse(&created_at),
            head_builds_on_lost,
            lost_builds_on_head,
        });
    }
    Ok(alerts)
}

pub async fn dismiss(state: &AppState, id: i64) -> anyhow::Result<bool> {
    let done = sqlx::query("UPDATE alerts SET dismissed_at = ? WHERE id = ? AND dismissed_at IS NULL")
        .bind(db::now())
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(done.rows_affected() == 1)
}

/// The device's disk holds `version` now: alerts about that game on that device whose lost
/// state is `version` or one it descends from are settled. The device has that state again, or
/// a newer one built on it; bringing the lost one back would now roll the device back.
pub async fn settle(state: &AppState, device: &str, game: &str, version: &str) -> anyhow::Result<()> {
    let mut held = known::ancestors(&mut *state.db.acquire().await?, version).await?;
    held.push(version.to_string());
    sqlx::query(
        "UPDATE alerts SET dismissed_at = ? WHERE device = ? AND game = ? AND dismissed_at IS NULL
           AND lost IN (SELECT value FROM json_each(?))",
    )
    .bind(db::now())
    .bind(device)
    .bind(game)
    .bind(serde_json::to_string(&held)?)
    .execute(&state.db)
    .await?;
    Ok(())
}
