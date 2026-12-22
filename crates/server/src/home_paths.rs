//! Versions whose files a Linux device stored with its home written out (`/var/home/<user>/…`
//! or `/home/<user>/…`) get `<home>/…`, the form every agent stores now. Fedora Atomic
//! (Silverblue, Kinoite, Bazzite) keeps the homes in `/var/home` and links `/home` to it. Until
//! agents compared real paths they knew the home only as `$HOME` named it, so the same save had
//! two paths and identical states looked different.
//!
//! Runs at every start and changes only what is still written out, so a second run does nothing.
//! Only the file list, the content hash computed from it and the prefix hint change; the package,
//! its hash and the files' hashes stay. A package keeps its entries under the old paths:
//! `pack::unpack` finds them by the new ones.
//!
//! Which user's home is meant comes from the device's last report: the folders it named for its
//! games. A device without one, or one that is not Linux, keeps its paths.

use std::collections::BTreeSet;

use spielstand_core::{pack, portable};
use spielstand_protocol::FileEntry;

use crate::db::Db;

const HOME_PARENTS: [&str; 2] = ["/var/home/", "/home/"];

/// The user of a written-out Linux home `path` lies in.
fn home_user(path: &str) -> Option<&str> {
    HOME_PARENTS
        .iter()
        .find_map(|parent| path.strip_prefix(parent)?.split_once('/'))
        .map(|(user, _)| user)
        .filter(|user| !user.is_empty())
}

/// The users whose homes a device's report names, from the folders and prefixes of its games.
/// The report is read loosely: only these two fields matter, whatever version wrote it.
pub fn reported_users(report: &str) -> BTreeSet<String> {
    let Ok(report) = serde_json::from_str::<serde_json::Value>(report) else {
        return BTreeSet::new();
    };
    let games = report["games"].as_array().cloned().unwrap_or_default();
    games
        .iter()
        .flat_map(|g| [&g["location"], &g["prefix"]])
        .filter_map(|v| v.as_str())
        .filter_map(|path| home_user(&format!("{path}/")).map(str::to_string))
        .collect()
}

/// `path` as `<home>/…` if it lies in the home of one of `users`.
fn portable_path(path: &str, users: &BTreeSet<String>) -> String {
    match home_user(path) {
        Some(user) if users.contains(user) => portable::linux_home_to_portable(path),
        _ => path.to_string(),
    }
}

/// A version's file list and prefix hint with `users`' homes as `<home>/…`; `None` when nothing
/// changes, or when two files would get the same path (then the version keeps its own).
pub fn rewritten(
    files: &[FileEntry],
    prefix: Option<&str>,
    users: &BTreeSet<String>,
) -> Option<(Vec<FileEntry>, Option<String>)> {
    let new_files: Vec<FileEntry> = files
        .iter()
        .map(|f| FileEntry {
            path: portable_path(&f.path, users),
            ..f.clone()
        })
        .collect();
    let new_prefix = prefix.map(|p| portable_path(p, users));
    let unchanged = new_files == files && new_prefix.as_deref() == prefix;
    let distinct: BTreeSet<&str> = new_files.iter().map(|f| f.path.as_str()).collect();
    (!unchanged && distinct.len() == new_files.len()).then_some((new_files, new_prefix))
}

/// Rewrites every version that still has a reported home written out; returns how many.
pub async fn normalize(db: &Db) -> anyhow::Result<usize> {
    let rows: Vec<(String, String, Option<String>, String)> = sqlx::query_as(
        r#"SELECT v.id, v.files_json, v.prefix, d.report FROM versions v JOIN devices d ON d.id = v.device
         WHERE d.os LIKE 'linux%' AND d.report IS NOT NULL
           AND (v.files_json LIKE '%"path":"/home/%' OR v.files_json LIKE '%"path":"/var/home/%'
                OR v.prefix LIKE '/home/%' OR v.prefix LIKE '/var/home/%')"#,
    )
    .fetch_all(db)
    .await?;
    let mut tx = db.begin().await?;
    let mut done = 0;
    for (id, files_json, prefix, report) in rows {
        let files: Vec<FileEntry> = serde_json::from_str(&files_json)?;
        let Some((files, prefix)) = rewritten(&files, prefix.as_deref(), &reported_users(&report)) else {
            continue;
        };
        // The mirror gets the new record too: a server rebuilt from it has no reports to tell the
        // homes from.
        sqlx::query(
            "UPDATE versions SET files_json = ?, content_hash = ?, prefix = ?, mirrored_at = NULL WHERE id = ?",
        )
            .bind(serde_json::to_string(&files)?)
            .bind(pack::content_hash(&files))
            .bind(prefix)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        done += 1;
    }
    tx.commit().await?;
    if done > 0 {
        tracing::info!("{done} versions: the home folder written out became <home>");
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(path: &str) -> FileEntry {
        FileEntry {
            path: path.into(),
            size: 1,
            sha256: "s".into(),
        }
    }

    fn users(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn the_report_names_the_homes() {
        let report = r#"{"games":[
            {"game":"A","location":"/var/home/tristan/.bs5","prefix":null},
            {"game":"B","location":"/home/deck","prefix":"/home/other/Games/B/prefix"},
            {"game":"C","location":"/var/mnt/games/x","prefix":null},
            {"game":"D","location":null}
        ]}"#;
        assert_eq!(reported_users(report), users(&["deck", "other", "tristan"]));
        assert_eq!(reported_users("not json"), users(&[]));
    }

    #[test]
    fn only_the_reported_homes_are_rewritten() {
        let files = [
            f("/var/home/tristan/.bs5/BS5Save_0.000"),
            f("/home/tristan/.bs5/vt7.ini"),
            f("/home/someone/x"),
            f("/var/mnt/games/x"),
            f("<root:steam>/userdata/1/x"),
        ];
        let (files, prefix) = rewritten(
            &files,
            Some("/var/home/tristan/Games/G/prefix"),
            &users(&["tristan"]),
        )
        .unwrap();
        let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "<home>/.bs5/BS5Save_0.000",
                "<home>/.bs5/vt7.ini",
                "/home/someone/x",
                "/var/mnt/games/x",
                "<root:steam>/userdata/1/x"
            ]
        );
        assert_eq!(prefix.as_deref(), Some("<home>/Games/G/prefix"));
    }

    #[test]
    fn nothing_to_do_or_two_files_on_one_path_leave_the_version_alone() {
        let tristan = users(&["tristan"]);
        assert_eq!(rewritten(&[f("<home>/x")], None, &tristan), None);
        assert_eq!(rewritten(&[f("/var/home/tristan/x")], None, &users(&[])), None);
        assert_eq!(
            rewritten(&[f("/var/home/tristan/x"), f("/home/tristan/x")], None, &tristan),
            None
        );
    }
}
