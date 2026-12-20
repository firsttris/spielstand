//! The person's SteamGridDB key. It is a secret: kept in the database (or set by
//! `SPIELSTAND_STEAMGRIDDB_KEY`, which wins), sent only to SteamGridDB's API, never back to the
//! browser, never logged and not in the mirror (it is not needed to rebuild a server and would
//! lie there in plain text; a new one takes a minute on SteamGridDB).

use std::{fmt, str::FromStr};

use spielstand_protocol::CoverKeyState;

use crate::app::AppState;

const SETTING: &str = "steamgriddb_key";

/// A key that prints as `ApiKey(…)` in logs and debug output.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(…)")
    }
}

/// A key goes into an HTTP header: printable ASCII without spaces, of a sane length.
impl FromStr for ApiKey {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let key = s.trim();
        if key.is_empty() || key.len() > 256 || !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err("not a SteamGridDB API key".into());
        }
        Ok(Self(key.to_string()))
    }
}

async fn saved(state: &AppState) -> anyhow::Result<Option<ApiKey>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM server_settings WHERE key = ?")
        .bind(SETTING)
        .fetch_optional(&state.db)
        .await?;
    Ok(row.and_then(|(v,)| v.parse().ok()))
}

/// The key in use, if any.
pub async fn current(state: &AppState) -> anyhow::Result<Option<ApiKey>> {
    match &state.settings.steamgriddb_key {
        Some(key) => Ok(Some(key.clone())),
        None => saved(state).await,
    }
}

pub async fn status(state: &AppState) -> anyhow::Result<CoverKeyState> {
    Ok(if state.settings.steamgriddb_key.is_some() {
        CoverKeyState::Environment
    } else if saved(state).await?.is_some() {
        CoverKeyState::Saved
    } else {
        CoverKeyState::None
    })
}

pub async fn save(state: &AppState, key: &ApiKey) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO server_settings (key, value) VALUES (?, ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(SETTING)
    .bind(key.expose())
    .execute(&state.db)
    .await?;
    Ok(())
}

pub async fn remove(state: &AppState) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM server_settings WHERE key = ?")
        .bind(SETTING)
        .execute(&state.db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_trimmed_checked_and_never_printed() {
        let key: ApiKey = "  0123456789abcdef0123456789abcdef\n".parse().unwrap();
        assert_eq!(key.expose(), "0123456789abcdef0123456789abcdef");
        assert_eq!(format!("{key:?}"), "ApiKey(…)");
        assert!("".parse::<ApiKey>().is_err());
        assert!("two words".parse::<ApiKey>().is_err());
        assert!("line\r\nbreak".parse::<ApiKey>().is_err());
        assert!("x".repeat(257).parse::<ApiKey>().is_err());
    }
}
