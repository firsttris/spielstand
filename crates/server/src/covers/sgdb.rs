//! SteamGridDB (`https://www.steamgriddb.com/api/v2`), the source for the covers Steam has none
//! of. Every call needs the person's own key as a bearer token; answers come in an envelope
//! `{success, data, errors}`. Calls and parameters as SteamGridDB's own client uses them
//! (`SteamGridDB/node-steamgriddb`, `src/index.ts`): `search/autocomplete/<name>`,
//! `grids/game/<id>` and `grids/steam/<app id>` with `dimensions`, `mimes`, `types`, `nsfw`,
//! `humor`, `epilepsy`. The pictures come from its CDN, which never gets the key.

use std::time::Duration;

use serde::{Deserialize, de::DeserializeOwned};

use super::key::ApiKey;

const TIMEOUT: Duration = Duration::from_secs(20);
/// Portrait covers in the size Steam's library uses, as still pictures the browser shows.
const DIMENSIONS: &str = "600x900";
const MIMES: &str = "image/png,image/jpeg,image/webp";

/// SteamGridDB's API and picture host; tests point both at a local stub.
#[derive(Clone, Debug)]
pub struct Source {
    pub api: String,
    pub cdn: String,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            api: "https://www.steamgriddb.com/api/v2".into(),
            cdn: "https://cdn2.steamgriddb.com".into(),
        }
    }
}

/// What SteamGridDB said; an `Err` next to it is a failure that may pass (network, 429, 5xx).
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome<T> {
    Found(T),
    /// Nothing there (404, another client error, `success: false`): a miss, not a retry.
    Missing,
    /// The key was refused (401): nothing more is asked until it changes.
    KeyRejected,
}

#[derive(Deserialize)]
struct Envelope<T> {
    success: bool,
    data: Option<T>,
}

/// A game in the search's answer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Hit {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub verified: bool,
    /// Seconds since the epoch, when known.
    pub release_date: Option<i64>,
}

/// A grid in the answer: the picture and its thumbnail.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Grid {
    pub id: u64,
    pub url: String,
    pub thumb: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

/// Which grids to ask for: by SteamGridDB's own game id or by a Steam app id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameRef {
    Sgdb(u64),
    Steam(u32),
}

/// How picky the grid list is: the automatic fetch leaves out jokes, the picker shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Automatic,
    Picker,
}

pub fn search_url(source: &Source, name: &str) -> anyhow::Result<reqwest::Url> {
    api_url(source, &["search", "autocomplete", name])
}

pub fn grids_url(source: &Source, game: GameRef, filter: Filter) -> anyhow::Result<reqwest::Url> {
    let (platform, id) = match game {
        GameRef::Sgdb(id) => ("game", id.to_string()),
        GameRef::Steam(app) => ("steam", app.to_string()),
    };
    let mut url = api_url(source, &["grids", platform, &id])?;
    url.query_pairs_mut()
        .append_pair("dimensions", DIMENSIONS)
        .append_pair("mimes", MIMES)
        .append_pair("types", "static")
        .append_pair("nsfw", "false")
        .append_pair("epilepsy", "false")
        .append_pair(
            "humor",
            match filter {
                Filter::Automatic => "false",
                Filter::Picker => "any",
            },
        );
    Ok(url)
}

/// The API's address with `segments` appended, each one encoded (a name may hold `/` or `?`).
fn api_url(source: &Source, segments: &[&str]) -> anyhow::Result<reqwest::Url> {
    let mut url = reqwest::Url::parse(&source.api)?;
    url.path_segments_mut()
        .map_err(|()| anyhow::anyhow!("SteamGridDB address cannot take a path"))?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}

/// Whether a picture may be downloaded from `url`: SteamGridDB's own hosts over HTTPS, or the
/// configured picture host (a stub in tests). An answer cannot send the server anywhere else.
pub fn is_picture_url(source: &Source, url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else {
        return false;
    };
    let on_cdn = reqwest::Url::parse(&source.cdn).is_ok_and(|cdn| cdn.origin() == url.origin());
    let on_sgdb = url.scheme() == "https"
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|h| h == "steamgriddb.com" || h.ends_with(".steamgriddb.com"));
    on_cdn || on_sgdb
}

/// Reads an answer: its status, then the envelope.
pub fn read<T: DeserializeOwned>(status: reqwest::StatusCode, body: &[u8]) -> anyhow::Result<Outcome<T>> {
    use reqwest::StatusCode;
    if status == StatusCode::UNAUTHORIZED {
        return Ok(Outcome::KeyRejected);
    }
    if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
        anyhow::bail!("SteamGridDB answered {status}");
    }
    if status.is_client_error() {
        return Ok(Outcome::Missing);
    }
    let envelope: Envelope<T> = serde_json::from_slice(body)?;
    Ok(match (envelope.success, envelope.data) {
        (true, Some(data)) => Outcome::Found(data),
        _ => Outcome::Missing,
    })
}

/// The client for SteamGridDB: follows no redirects, so a picture is only ever fetched from where
/// [`is_picture_url`] allowed.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("spielstand-server/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// One API call with the key. The key goes into the header only, never into a URL or a message.
async fn get<T: DeserializeOwned>(
    http: &reqwest::Client,
    key: &ApiKey,
    url: reqwest::Url,
) -> anyhow::Result<Outcome<T>> {
    let res = http.get(url).bearer_auth(key.expose()).send().await?;
    let status = res.status();
    let body = res.bytes().await?;
    read(status, &body)
}

pub async fn search(
    http: &reqwest::Client,
    source: &Source,
    key: &ApiKey,
    name: &str,
) -> anyhow::Result<Outcome<Vec<Hit>>> {
    get(http, key, search_url(source, name)?).await
}

/// The portrait covers of a game, best first (SteamGridDB's order), only those on allowed hosts.
pub async fn grids(
    http: &reqwest::Client,
    source: &Source,
    key: &ApiKey,
    game: GameRef,
    filter: Filter,
) -> anyhow::Result<Outcome<Vec<Grid>>> {
    let found = get::<Vec<Grid>>(http, key, grids_url(source, game, filter)?).await?;
    Ok(match found {
        Outcome::Found(grids) => Outcome::Found(
            grids
                .into_iter()
                .filter(|g| is_picture_url(source, &g.url) && is_picture_url(source, &g.thumb))
                .collect(),
        ),
        other => other,
    })
}

#[cfg(test)]
mod tests {
    use reqwest::StatusCode;

    use super::*;

    #[test]
    fn names_are_one_encoded_path_segment() {
        let url = search_url(&Source::default(), "Half-Life 2: Episode One/Two?").unwrap();
        assert_eq!(
            url.as_str(),
            "https://www.steamgriddb.com/api/v2/search/autocomplete/Half-Life%202:%20Episode%20One%2FTwo%3F"
        );
    }

    #[test]
    fn grids_are_asked_for_as_still_portrait_pictures() {
        let url = grids_url(&Source::default(), GameRef::Steam(1145360), Filter::Automatic).unwrap();
        assert_eq!(url.path(), "/api/v2/grids/steam/1145360");
        let query: std::collections::BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["dimensions"], "600x900");
        assert_eq!(query["types"], "static");
        assert_eq!(query["nsfw"], "false");
        assert_eq!(query["humor"], "false");
        assert!(!query["mimes"].contains("gif"));
        let picker = grids_url(&Source::default(), GameRef::Sgdb(7), Filter::Picker).unwrap();
        assert_eq!(picker.path(), "/api/v2/grids/game/7");
        assert!(picker.query().unwrap().contains("humor=any"));
    }

    #[test]
    fn pictures_come_only_from_steamgriddb() {
        let source = Source::default();
        assert!(is_picture_url(
            &source,
            "https://cdn2.steamgriddb.com/grid/abc.png"
        ));
        assert!(is_picture_url(&source, "https://steamgriddb.com/x.jpg"));
        assert!(!is_picture_url(
            &source,
            "http://cdn2.steamgriddb.com/grid/abc.png"
        ));
        assert!(!is_picture_url(
            &source,
            "https://cdn2.steamgriddb.com.evil.example/a.png"
        ));
        assert!(!is_picture_url(&source, "https://evilsteamgriddb.com/a.png"));
        assert!(!is_picture_url(
            &source,
            "https://cdn2.steamgriddb.com:8443/a.png"
        ));
        assert!(!is_picture_url(&source, "http://127.0.0.1:9/a.png"));
        assert!(!is_picture_url(&source, "file:///etc/passwd"));
        let stub = Source {
            api: "http://127.0.0.1:9/api".into(),
            cdn: "http://127.0.0.1:9".into(),
        };
        assert!(is_picture_url(&stub, "http://127.0.0.1:9/grid/1.png"));
        assert!(!is_picture_url(&stub, "http://127.0.0.1:10/grid/1.png"));
    }

    #[test]
    fn answers_are_found_missing_refused_or_worth_another_try() {
        let ok = br#"{"success":true,"data":[{"id":1,"name":"Hades","types":["steam"],"verified":true,"release_date":1600300800}]}"#;
        let Outcome::Found(hits) = read::<Vec<Hit>>(StatusCode::OK, ok).unwrap() else {
            panic!("found");
        };
        assert_eq!(hits[0].name, "Hades");
        assert_eq!(hits[0].release_date, Some(1600300800));
        let failed = br#"{"success":false,"errors":["Game not found"]}"#;
        assert_eq!(
            read::<Vec<Hit>>(StatusCode::OK, failed).unwrap(),
            Outcome::Missing
        );
        assert_eq!(
            read::<Vec<Hit>>(StatusCode::NOT_FOUND, failed).unwrap(),
            Outcome::Missing
        );
        assert_eq!(
            read::<Vec<Hit>>(StatusCode::FORBIDDEN, b"").unwrap(),
            Outcome::Missing
        );
        assert_eq!(
            read::<Vec<Hit>>(StatusCode::UNAUTHORIZED, b"").unwrap(),
            Outcome::KeyRejected
        );
        assert!(read::<Vec<Hit>>(StatusCode::TOO_MANY_REQUESTS, b"").is_err());
        assert!(read::<Vec<Hit>>(StatusCode::BAD_GATEWAY, b"").is_err());
        assert!(read::<Vec<Hit>>(StatusCode::OK, b"<html>").is_err());
    }
}
