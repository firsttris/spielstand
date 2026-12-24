//! Where the messages go. The address is a secret, handled like the SteamGridDB key
//! (`covers::key`): kept in the database, never sent back to the browser, never logged and not
//! in the mirror.

use reqwest::Url;
use spielstand_protocol::{ErrorCode, NotifyKind, NotifyTarget};

use crate::{
    app::AppState,
    error::{ApiResult, AppError},
};

const SETTING: &str = "notify_target";

/// A target whose address was checked.
#[derive(Clone)]
pub struct Target {
    pub given: NotifyTarget,
    pub url: Url,
}

/// An ntfy address names one topic: `https://ntfy.sh/topic`, or below a path of one's own server.
pub fn topic(url: &Url) -> Option<&str> {
    url.path_segments()?.next_back().filter(|topic| !topic.is_empty())
}

pub fn check(given: NotifyTarget) -> ApiResult<Target> {
    let refused = || {
        AppError::refused(
            ErrorCode::NotifyAddressInvalid,
            "not an http(s) address, or no topic in it",
        )
    };
    let url = Url::parse(given.url.trim()).map_err(|_| refused())?;
    let usable = matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && (given.kind == NotifyKind::Webhook || topic(&url).is_some());
    if usable {
        Ok(Target { given, url })
    } else {
        Err(refused())
    }
}

pub async fn load(state: &AppState) -> anyhow::Result<Option<Target>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM server_settings WHERE key = ?")
        .bind(SETTING)
        .fetch_optional(&state.db)
        .await?;
    Ok(row
        .and_then(|(json,)| serde_json::from_str(&json).ok())
        .and_then(|given| check(given).ok()))
}

pub async fn save(state: &AppState, target: &Target) -> anyhow::Result<()> {
    sqlx::query(
        "INSERT INTO server_settings (key, value) VALUES (?, ?)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(SETTING)
    .bind(serde_json::to_string(&target.given)?)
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
    use spielstand_protocol::Language;

    fn of(kind: NotifyKind, url: &str) -> ApiResult<Target> {
        check(NotifyTarget {
            kind,
            url: url.into(),
            language: Language::De,
        })
    }

    #[test]
    fn an_address_is_checked_before_it_is_kept() {
        assert!(of(NotifyKind::Ntfy, " https://ntfy.sh/my-saves ").is_ok());
        assert!(of(NotifyKind::Ntfy, "https://ntfy.sh/").is_err(), "no topic");
        assert!(of(NotifyKind::Webhook, "http://hook.lan/").is_ok());
        for wrong in ["", "ntfy.sh/topic", "file:///etc/passwd", "ftp://a/b"] {
            assert!(of(NotifyKind::Webhook, wrong).is_err(), "{wrong}");
        }
    }
}
