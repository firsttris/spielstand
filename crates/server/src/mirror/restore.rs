//! Rebuilds a lost server from its mirror. What can be restored is, whatever is wrong with the
//! rest; what could not is named in the error. A second run only adds what is still missing, so
//! an interrupted restore, or one after a damaged file was put back, goes on where it was.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::{
    Record, Remote, settings,
    state::{self, Heads, Mark, MirrorState},
};
use crate::{
    app::AppState,
    blobs, db,
    importer::IMPORT_DEVICE,
    leftovers,
    versions::{self, NewVersion, is_version_id},
};

/// Restores what people chose, every version with its marks, then the current states. The choices
/// come first: cut off after them, no game is synced that was only backed up. Devices come back without
/// tokens: pair them again. Returns how many versions were added; with anything missing, an
/// error that names it, after everything else was restored.
pub async fn restore(state: &AppState, remote: &dyn Remote) -> anyhow::Result<usize> {
    let files = remote.list().await?;
    let records = state::records(&files);
    anyhow::ensure!(
        !records.is_empty(),
        "the mirror holds no versions: check SPIELSTAND_MIRROR"
    );
    let ids: BTreeSet<&str> = records.iter().map(|(id, _)| *id).collect();
    refuse_other_versions(state, &ids).await?;
    let mirrored = state::read(state, remote).await?;

    let tmp = tempfile::tempdir_in(&state.settings.data_dir)?;
    let mut restored = 0;
    let mut problems: Vec<String> = mirrored
        .damaged
        .iter()
        .map(|file| format!("{file} is damaged, so what it says is missing here"))
        .collect();
    problems.extend(settings::restore(state, remote).await?);
    for (_, record) in &records {
        match restore_one(state, remote, record, &mirrored, tmp.path()).await {
            Ok(added) => restored += usize::from(added),
            Err(e) => problems.push(format!("{record}: {e:#}")),
        }
    }
    problems.extend(without_record(&files));
    state::restore_removed(state, &mirrored.removed).await?;
    problems.extend(restore_heads(state, &mirrored.heads, &ids).await?);
    anyhow::ensure!(
        problems.is_empty(),
        "restored {restored} versions, but not everything:\n- {}",
        problems.join("\n- ")
    );
    Ok(restored)
}

/// The packages no record tells the game, PC and parent of.
fn without_record(files: &[String]) -> impl Iterator<Item = String> {
    let present: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    files.iter().filter_map(move |file| {
        let record = format!("{}.json", file.strip_suffix(".tar.zst")?);
        (!present.contains(record.as_str())).then(|| format!("{file}: its record (.json) is missing"))
    })
}

/// A server that went on without its history has current states of its own; the ones in the
/// mirror could not simply take their place.
async fn refuse_other_versions(state: &AppState, mirrored: &BTreeSet<&str>) -> anyhow::Result<()> {
    let own: Vec<(String,)> = sqlx::query_as("SELECT id FROM versions")
        .fetch_all(&state.db)
        .await?;
    let other = own.iter().filter(|(id,)| !mirrored.contains(id.as_str())).count();
    anyhow::ensure!(
        other == 0,
        "this server already holds {other} versions the mirror does not have. Restore into an empty \
         data folder (SPIELSTAND_DATA)"
    );
    Ok(())
}

/// Restores the version of one record; `false` if the server has it already.
async fn restore_one(
    state: &AppState,
    remote: &dyn Remote,
    record_rel: &str,
    mirrored: &MirrorState,
    tmp: &Path,
) -> anyhow::Result<bool> {
    let local = tmp.join("record.json");
    remote.get(record_rel, &local).await?;
    let record: Record = serde_json::from_slice(&std::fs::read(&local)?)?;
    anyhow::ensure!(
        is_version_id(&record.meta.id),
        "{:?} is not a version id",
        record.meta.id
    );
    let (blobs_dir, sha) = (state.settings.blobs_dir(), &record.meta.blob_sha256);
    leftovers::claim(&state.db, sha).await?;
    if !blobs::holds(&blobs_dir, sha).await? {
        let package = tmp.join("package");
        remote.get(&state::package_of(record_rel), &package).await?;
        anyhow::ensure!(
            spielstand_core::pack::sha256_file(&package)? == *sha,
            "its package is damaged"
        );
        blobs::store_file(&blobs_dir, &package, sha).await?;
    }
    insert(state, record, mirrored).await
}

fn is_head(mirrored: &MirrorState, game: &str, id: &str) -> bool {
    mirrored.heads.get(game).is_some_and(|head| head == id)
}

/// The marks of a version: as the mirror's server last had them, or as they were when the
/// version was copied, if an older server wrote the mirror.
fn mark_of(record: &Record, mirrored: &MirrorState) -> Mark {
    let mark = mirrored.marks.get(&record.meta.id).cloned().unwrap_or(Mark {
        pinned: record.pinned,
        label: record.label.clone(),
        branch: record.branch,
        ..Mark::default()
    });
    // The current state was chosen; the marks may be from just before.
    let is_head = is_head(mirrored, &record.meta.game, &record.meta.id);
    Mark {
        conflict_since: mark.conflict_since.filter(|_| !is_head),
        ..mark
    }
}

/// Adds the mirror's marks to a version that is here already: imported before the restore, or in a
/// backup of the server's data that is older than the mirror. What was set here stays. Retention
/// must not remove what is kept there or the current state, so such a version leaves the trash.
/// An imported version is the mirror's from then on.
async fn add_marks(
    tx: &mut sqlx::SqliteConnection,
    id: &str,
    mark: &Mark,
    is_head: bool,
) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE versions SET pinned = pinned OR ?1, label = COALESCE(label, ?2),
             deleted_at = CASE WHEN ?1 OR ?3 THEN NULL ELSE deleted_at END,
             mirrored_at = CASE device WHEN ?4 THEN COALESCE(mirrored_at, ?5) ELSE mirrored_at END
         WHERE id = ?6",
    )
    .bind(mark.pinned)
    .bind(&mark.label)
    .bind(is_head)
    .bind(IMPORT_DEVICE)
    .bind(db::now())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    Ok(())
}

/// Inserts a version with its device, marks and open conflict, all or nothing.
async fn insert(state: &AppState, record: Record, mirrored: &MirrorState) -> anyhow::Result<bool> {
    let mark = mark_of(&record, mirrored);
    let (id, game, device) = (
        record.meta.id.clone(),
        record.meta.game.clone(),
        record.meta.device.clone(),
    );
    let mut tx = state.db.begin().await?;
    sqlx::query("INSERT OR IGNORE INTO devices (id, name, created_at) VALUES (?, ?, ?)")
        .bind(&device)
        .bind(&record.device_name)
        .bind(db::now())
        .execute(&mut *tx)
        .await?;
    let known: Option<(String,)> = sqlx::query_as("SELECT id FROM versions WHERE id = ?")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?;
    if known.is_some() {
        let is_head = is_head(mirrored, &game, &id);
        add_marks(&mut tx, &id, &mark, is_head).await?;
        tx.commit().await?;
        return Ok(false);
    }
    let version = NewVersion {
        meta: record.meta,
        pinned: mark.pinned,
        label: mark.label,
    };
    versions::insert(&mut tx, &state.settings.blobs_dir(), &version, mark.branch).await?;
    sqlx::query("UPDATE versions SET mirrored_at = ? WHERE id = ?")
        .bind(db::now())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if let Some(since) = mark.conflict_since {
        sqlx::query("INSERT INTO conflicts (version, game, device, created_at) VALUES (?, ?, ?, ?)")
            .bind(&id)
            .bind(&game)
            .bind(&device)
            .bind(since)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// The mirror's current states that are not current here wait for a person, who may load them much
/// later: retention must not remove one before.
async fn keep_other_heads(state: &AppState, heads: &Heads) -> anyhow::Result<()> {
    for (game, id) in heads {
        sqlx::query(
            "UPDATE versions SET pinned = 1, deleted_at = NULL WHERE id = ?1 AND game = ?2
             AND (SELECT head FROM games WHERE id = ?2) != ?1",
        )
        .bind(id)
        .bind(game)
        .execute(&state.db)
        .await?;
    }
    Ok(())
}

/// Makes the mirror's current states current, for games that have none here. Returns what a
/// person has to look at: games left without one, and games with another one.
async fn restore_heads(
    state: &AppState,
    heads: &Heads,
    mirrored: &BTreeSet<&str>,
) -> anyhow::Result<Vec<String>> {
    for (game, id) in heads {
        sqlx::query(
            "UPDATE games SET head = v.id, updated_at = ? FROM versions v
             WHERE games.id = ? AND games.head IS NULL AND v.id = ? AND v.game = games.id",
        )
        .bind(db::now())
        .bind(game)
        .bind(id)
        .execute(&state.db)
        .await?;
    }
    keep_other_heads(state, heads).await?;
    let now: BTreeMap<String, Option<String>> = sqlx::query_as("SELECT id, head FROM games")
        .fetch_all(&state.db)
        .await?
        .into_iter()
        .collect();
    let other = heads
        .iter()
        .filter_map(|(game, id)| Some((game, id, now.get(game)?.as_deref()?)))
        .filter(|(_, id, head)| id != head)
        .map(|(game, id, head)| {
            if mirrored.contains(head) {
                // This server's data is older than the mirror (a backup), or newer; only a
                // person knows which.
                format!(
                    "{game}: the current state here stays {head}, in the mirror it is {id}; that one is \
                     kept, and to continue from it, open the game in the web UI and load it"
                )
            } else {
                format!("{game}: a PC uploaded a new current state during the restore; check its versions")
            }
        });
    // A version from a PC always made a current state; imported ones alone have none.
    let played: Vec<(String,)> = sqlx::query_as("SELECT DISTINCT game FROM versions WHERE device != ?")
        .bind(IMPORT_DEVICE)
        .fetch_all(&state.db)
        .await?;
    let without: BTreeSet<&str> = heads
        .keys()
        .chain(played.iter().map(|(game,)| game))
        .filter(|game| !matches!(now.get(*game), Some(Some(_))))
        .map(String::as_str)
        .collect();
    Ok(other.chain(without_head(&without)).collect())
}

fn without_head(games: &BTreeSet<&str>) -> Option<String> {
    let names = games.iter().copied().collect::<Vec<_>>().join(", ");
    (!games.is_empty()).then(|| {
        format!(
            "no current state for: {names}. Its version could not be restored, or the mirror's list of \
             current states (_state/heads.json) lacks the game: an empty server of an older version \
             overwrites that list when it starts on the mirror before the restore. If you can, put the \
             damaged file or an earlier heads.json back (Google Drive: right-click it, \"Manage \
             versions\") and run the restore again. Otherwise pair a PC, open each game in the web UI and load the \
             version to continue from"
        )
    })
}
