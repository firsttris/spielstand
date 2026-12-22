//! What the mirror keeps besides the versions, in `_state/`: the current state of every game
//! (`heads.json`, the format of every server so far) and the marks people set on versions with
//! the open conflicts (`server.json`), and with them whose mirror it is.
//!
//! A server without its data must not write its emptiness over them: they are all that tells a
//! rebuild which version of a game is the current one. So a server writes only to a mirror that
//! is its own, and keeps what the mirror knows about games and versions it lacks itself.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{Remote, kept};
use crate::{app::AppState, importer::IMPORT_DEVICE};

pub const DIR: &str = "_state";
const HEADS: &str = "_state/heads.json";
const SERVER: &str = "_state/server.json";
const SERVER_ID: &str = "server_id";

/// The current version of each game.
pub type Heads = BTreeMap<String, String>;
/// By version id. Every version of the server is in it, marked or not: one that is missing
/// came from a server too old to write this file.
pub type Marks = BTreeMap<String, Mark>;

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Mark {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub branch: bool,
    /// Since when a conflict over it waits for a choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict_since: Option<String>,
    /// Not copied yet when this was written: the mirror may lack it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pending: bool,
}

/// What is left of a version removed for good (`gc`): its place in the history.
#[derive(Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Removed {
    id: String,
    game: String,
    parent: Option<String>,
    merged_from: Option<String>,
    content_hash: Option<String>,
    session_seconds: Option<i64>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ServerState {
    id: String,
    versions: Marks,
    removed: Vec<Removed>,
}

/// What `_state/` held; empty where a file is missing or not readable as what it should be.
#[derive(Default)]
pub struct MirrorState {
    server: String,
    pub marks: Marks,
    pub removed: Vec<Removed>,
    pub heads: Heads,
    /// The files that are there but not readable as what they should be.
    pub damaged: Vec<String>,
}

pub async fn put_json(
    state: &AppState,
    remote: &dyn Remote,
    value: &impl Serialize,
    rel: &str,
) -> anyhow::Result<()> {
    let file = tempfile::NamedTempFile::new_in(state.settings.tmp_dir())?;
    std::fs::write(file.path(), serde_json::to_vec_pretty(value)?)?;
    remote.put(file.path(), rel).await
}

/// The JSON file `rel`, or its default if it is not among `files` or damaged. That it could not
/// be fetched is an error: it may well hold something. A damaged one is added to `damaged`.
pub async fn get_json<T: DeserializeOwned + Default>(
    state: &AppState,
    remote: &dyn Remote,
    files: &[String],
    rel: &str,
    damaged: &mut Vec<String>,
) -> anyhow::Result<T> {
    if !files.iter().any(|f| f == rel) {
        return Ok(T::default());
    }
    let dir = tempfile::tempdir_in(&state.settings.data_dir)?;
    let local = dir.path().join("state.json");
    remote.get(rel, &local).await?;
    Ok(
        serde_json::from_slice(&std::fs::read(&local)?).unwrap_or_else(|e| {
            tracing::warn!("mirror: {rel} is damaged: {e}");
            damaged.push(rel.to_string());
            T::default()
        }),
    )
}

pub async fn read(state: &AppState, remote: &dyn Remote) -> anyhow::Result<MirrorState> {
    let files = remote.list_dir(DIR).await?;
    let mut damaged = vec![];
    let server: ServerState = get_json(state, remote, &files, SERVER, &mut damaged).await?;
    let heads = get_json(state, remote, &files, HEADS, &mut damaged).await?;
    Ok(MirrorState {
        server: server.id,
        marks: server.versions,
        removed: server.removed,
        heads,
        damaged,
    })
}

/// The version records among the mirror's `files`: the version's id and the path.
pub fn records(files: &[String]) -> Vec<(&str, &str)> {
    files
        .iter()
        .filter(|f| !f.starts_with("_state/"))
        .filter_map(|f| {
            let path = f.strip_suffix(".json")?;
            Some((path.rsplit('/').next()?, f.as_str()))
        })
        .collect()
}

/// The path of the package next to a record.
pub fn package_of(record: &str) -> String {
    format!("{}.tar.zst", record.trim_end_matches(".json"))
}

/// The id this server signs its mirror with, made on first use.
async fn server_id(state: &AppState) -> anyhow::Result<String> {
    sqlx::query("INSERT OR IGNORE INTO server_settings (key, value) VALUES (?, ?)")
        .bind(SERVER_ID)
        .bind(uuid::Uuid::new_v4().to_string())
        .execute(&state.db)
        .await?;
    let (id,): (String,) = sqlx::query_as("SELECT value FROM server_settings WHERE key = ?")
        .bind(SERVER_ID)
        .fetch_one(&state.db)
        .await?;
    Ok(id)
}

/// Whether the versions `mirrored` were put there by this server (or restored from there): it
/// knows one that no other server can have. An import makes the same ids on every server, so an
/// imported version says nothing until it was copied; knowing all of them is enough only if no
/// server signed the mirror, which could have marks of its own to lose.
async fn are_ours(state: &AppState, signed: bool, mirrored: &BTreeSet<&str>) -> anyhow::Result<bool> {
    if mirrored.is_empty() {
        return Ok(true);
    }
    let own: Vec<(String, bool)> =
        sqlx::query_as("SELECT id, mirrored_at IS NOT NULL OR device != ? FROM versions")
            .bind(IMPORT_DEVICE)
            .fetch_all(&state.db)
            .await?;
    let shared: Vec<bool> = own
        .iter()
        .filter(|(id, _)| mirrored.contains(id.as_str()))
        .map(|(_, telling)| *telling)
        .collect();
    Ok(shared.contains(&true) || (!signed && shared.len() == mirrored.len()))
}

/// Every version the mirror does not list has to be copied, also one that went to another mirror
/// before, or into the empty folder a disk is mounted on.
async fn copy_all_but(state: &AppState, mirrored: &BTreeSet<&str>) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE versions SET mirrored_at = NULL
         WHERE mirrored_at IS NOT NULL AND id NOT IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(mirrored)?)
    .execute(&state.db)
    .await?;
    Ok(())
}

/// Whether a version the mirror only announces counts as copied here: it went to another mirror
/// while this one was away, so only the files tell what this one holds.
async fn only_announces(state: &AppState, marks: &Marks) -> anyhow::Result<bool> {
    let pending: Vec<&String> = marks
        .iter()
        .filter(|(_, mark)| mark.pending)
        .map(|(id, _)| id)
        .collect();
    let (copied,): (i64,) = sqlx::query_as(
        "SELECT COUNT(*) FROM versions
         WHERE mirrored_at IS NOT NULL AND id IN (SELECT value FROM json_each(?))",
    )
    .bind(serde_json::to_string(&pending)?)
    .fetch_one(&state.db)
    .await?;
    Ok(copied > 0)
}

/// What the mirror holds, if this server may write to it: it is this server's own, or it holds
/// no versions yet.
pub async fn claim(state: &AppState, remote: &dyn Remote) -> anyhow::Result<MirrorState> {
    let found = read(state, remote).await?;
    let own = found.server == server_id(state).await?;
    if own && !only_announces(state, &found.marks).await? {
        copy_all_but(state, &found.marks.keys().map(String::as_str).collect()).await?;
        return Ok(found);
    }
    let files = remote.list().await?;
    let packages: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let mirrored: BTreeSet<&str> = records(&files)
        .into_iter()
        .filter(|(_, record)| packages.contains(package_of(record).as_str()))
        .map(|(id, _)| id)
        .collect();
    anyhow::ensure!(
        own || are_ours(state, !found.server.is_empty(), &mirrored).await?,
        "the mirror holds {} versions of another server, so nothing was copied. To rebuild a \
         lost server, stop this one and run `spielstand-server restore-from-mirror` with an empty data \
         folder. To start over, set SPIELSTAND_MIRROR to an empty folder",
        mirrored.len()
    );
    copy_all_but(state, &mirrored).await?;
    Ok(found)
}

/// Id, pinned, label, branch, conflict since, pending.
type MarkRow = (String, bool, Option<String>, bool, Option<String>, bool);

async fn marks(state: &AppState) -> anyhow::Result<Marks> {
    let rows: Vec<MarkRow> = sqlx::query_as(
        "SELECT v.id, v.pinned, v.label, v.branch, c.created_at, v.mirrored_at IS NULL FROM versions v
         LEFT JOIN conflicts c ON c.version = v.id AND c.resolved_at IS NULL",
    )
    .fetch_all(&state.db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, pinned, label, branch, conflict_since, pending)| {
            let mark = Mark {
                pinned,
                label,
                branch,
                conflict_since,
                pending,
            };
            (id, mark)
        })
        .collect())
}

async fn removed(state: &AppState) -> anyhow::Result<Vec<Removed>> {
    Ok(
        sqlx::query_as(
            "SELECT id, game, parent, merged_from, content_hash, session_seconds FROM removed_versions ORDER BY id",
        )
        .fetch_all(&state.db)
        .await?,
    )
}

/// Brings the history of removed versions back, except of those that are here.
pub async fn restore_removed(state: &AppState, removed: &[Removed]) -> anyhow::Result<()> {
    let mut tx = state.db.begin().await?;
    for r in removed {
        sqlx::query(
            "INSERT OR IGNORE INTO removed_versions (id, game, parent, merged_from, content_hash, session_seconds)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE NOT EXISTS (SELECT 1 FROM versions WHERE id = ?1)",
        )
        .bind(&r.id)
        .bind(&r.game)
        .bind(&r.parent)
        .bind(&r.merged_from)
        .bind(&r.content_hash)
        .bind(r.session_seconds)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The marks of `before` worth writing again for versions this server lacks: a restore may still
/// bring them back. An empty one says that a mark was taken away; it stays as long as the mirror
/// holds the version. Only if there are such marks, the mirror is listed to find out.
pub async fn still_told(state: &AppState, remote: &dyn Remote, before: Marks) -> anyhow::Result<Marks> {
    let own: BTreeSet<String> = sqlx::query_as("SELECT id FROM versions")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .map(|(id,)| id)
        .collect();
    let lacking: Marks = before
        .into_iter()
        .filter(|(id, _)| !own.contains(id))
        .map(|(id, mark)| {
            let pending = false;
            (id, Mark { pending, ..mark })
        })
        .collect();
    let empty = Mark::default();
    if lacking.values().all(|mark| *mark != empty) {
        return Ok(lacking);
    }
    let files = remote.list().await?;
    let held: BTreeSet<&str> = records(&files).into_iter().map(|(id, _)| id).collect();
    Ok(lacking
        .into_iter()
        .filter(|(id, mark)| *mark != empty || held.contains(id.as_str()))
        .collect())
}

/// Writes the marks of every version, and those of `before` for versions this server lacks.
pub async fn write_marks(state: &AppState, remote: &dyn Remote, before: Marks) -> anyhow::Result<()> {
    let server = ServerState {
        id: server_id(state).await?,
        versions: before.into_iter().chain(marks(state).await?).collect(),
        removed: removed(state).await?,
    };
    put_json(state, remote, &server, SERVER).await
}

/// Writes the current states whose version is in the mirror. For any other game what the mirror
/// said `before` stays: a restore can use it, and this server knows nothing better. A replaced one it does not know is kept in a list of its own.
pub async fn write_heads(state: &AppState, remote: &dyn Remote, before: Heads) -> anyhow::Result<()> {
    let own: Vec<(String, String)> = sqlx::query_as(
        "SELECT g.id, g.head FROM games g JOIN versions v ON v.id = g.head WHERE v.mirrored_at IS NOT NULL",
    )
    .fetch_all(&state.db)
    .await?;
    let heads: Heads = before.clone().into_iter().chain(own).collect();
    kept::keep_unknown(state, remote, &before, &heads).await?;
    put_json(state, remote, &heads, HEADS).await
}
