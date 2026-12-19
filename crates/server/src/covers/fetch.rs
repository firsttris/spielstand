//! Where Steam keeps a game's portrait cover. Apps published since 2024 keep their library art under
//! a content-hashed folder, so the URL cannot be guessed from the app id; Steam's store asks
//! `IStoreBrowseService/GetItems` with `include_assets` and fills the file name into
//! `asset_url_format` (Valve's `store/assetutils.js`; fields in `steammessages_storebrowse.proto`:
//! `library_capsule` 300×450, `library_capsule_2x` 600×900). The call needs no key and takes many
//! apps at once.

use std::{collections::BTreeMap, time::Duration};

use serde::Deserialize;

use super::store::MAX_COVER;

/// Apps per `GetItems` call.
pub const BATCH: usize = 20;
const TIMEOUT: Duration = Duration::from_secs(20);

/// The two Steam hosts the server talks to; tests point them at a local stub.
#[derive(Clone, Debug)]
pub struct Source {
    pub api: String,
    pub cdn: String,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            api: "https://api.steampowered.com".into(),
            cdn: "https://shared.akamai.steamstatic.com".into(),
        }
    }
}

#[derive(Deserialize)]
struct Answer {
    response: Items,
}

#[derive(Deserialize)]
struct Items {
    #[serde(default)]
    store_items: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    appid: Option<u32>,
    assets: Option<Assets>,
}

#[derive(Deserialize)]
struct Assets {
    asset_url_format: Option<String>,
    library_capsule: Option<String>,
    library_capsule_2x: Option<String>,
}

pub fn items_url(source: &Source, apps: &[u32]) -> String {
    let ids: Vec<_> = apps.iter().map(|a| serde_json::json!({ "appid": a })).collect();
    let input = serde_json::json!({
        "ids": ids,
        "context": { "language": "english", "country_code": "US" },
        "data_request": { "include_assets": true },
    });
    format!(
        "{}/IStoreBrowseService/GetItems/v1/?input_json={}",
        source.api,
        urlencode(&input.to_string())
    )
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// App id → URL of its portrait cover, for the apps that have one. A format that does not point
/// into the app's own folder is ignored.
pub fn cover_urls(source: &Source, answer: &[u8]) -> anyhow::Result<BTreeMap<u32, String>> {
    let answer: Answer = serde_json::from_slice(answer)?;
    Ok(answer
        .response
        .store_items
        .into_iter()
        .filter_map(|item| {
            let app = item.appid?;
            let assets = item.assets?;
            let format = assets.asset_url_format?;
            let file = assets.library_capsule_2x.or(assets.library_capsule)?;
            let folder = format!("{}/store_item_assets/steam/apps/{app}/", source.cdn);
            let url = format!(
                "{}/store_item_assets/{}",
                source.cdn,
                format.replace("${FILENAME}", &file)
            );
            // Checked on the URL as it will be requested: `%2e%2e` is `..` to a URL parser.
            within(&folder, &url).then_some((app, url))
        })
        .collect())
}

/// Whether `url`, once resolved, stays on the host of `folder` and below its path.
fn within(folder: &str, url: &str) -> bool {
    match (reqwest::Url::parse(folder), reqwest::Url::parse(url)) {
        (Ok(folder), Ok(url)) => url.origin() == folder.origin() && url.path().starts_with(folder.path()),
        _ => false,
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(concat!("spielstand-server/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// Asks Steam where the covers of these apps are.
pub async fn locate(
    http: &reqwest::Client,
    source: &Source,
    apps: &[u32],
) -> anyhow::Result<BTreeMap<u32, String>> {
    let body = http
        .get(items_url(source, apps))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    cover_urls(source, &body)
}

/// Downloads one cover; `Ok(None)` when Steam has none that can be kept (a client error such as
/// 404 but not 429, or an answer too large to be a cover), an error when it may work later. A
/// lasting failure must be a miss: an error ends the round, and the same app would end every round.
pub async fn download(http: &reqwest::Client, url: &str) -> anyhow::Result<Option<Vec<u8>>> {
    let mut res = http.get(url).send().await?;
    if res.status().is_client_error() && res.status() != reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Ok(None);
    }
    res = res.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_COVER {
            return Ok(None);
        }
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape of a real answer (Hades: an old app without a hash folder; a new one with).
    const ANSWER: &str = r#"{"response":{"store_items":[
        {"item_type":0,"id":1145360,"success":1,"appid":1145360,"assets":{
            "asset_url_format":"steam/apps/1145360/${FILENAME}?t=1758127023",
            "header":"header.jpg","library_capsule":"library_600x900.jpg","library_capsule_2x":"library_600x900_2x.jpg"}},
        {"appid":1145350,"assets":{
            "asset_url_format":"steam/apps/1145350/${FILENAME}?t=1779901265",
            "library_capsule":"2ba1/library_capsule.jpg"}},
        {"appid":42,"assets":{"asset_url_format":"steam/apps/43/${FILENAME}","library_capsule":"x.jpg"}},
        {"appid":7,"assets":{"asset_url_format":"steam/apps/7/${FILENAME}","header":"header.jpg"}},
        {"appid":8,"success":2}
    ]}}"#;

    #[test]
    fn the_tall_capsule_is_taken_from_the_apps_own_folder() {
        let source = Source::default();
        let urls = cover_urls(&source, ANSWER.as_bytes()).unwrap();
        assert_eq!(
            urls,
            BTreeMap::from([
                (
                    1145360,
                    "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1145360/library_600x900_2x.jpg?t=1758127023".into()
                ),
                (
                    1145350,
                    "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/1145350/2ba1/library_capsule.jpg?t=1779901265".into()
                ),
            ])
        );
    }

    /// Encoded dots are dots to a URL parser: they must not lead out of the app's folder.
    #[test]
    fn encoded_dots_do_not_lead_out_of_the_apps_folder() {
        let answer = r#"{"response":{"store_items":[{"appid":42,"assets":{
            "asset_url_format":"steam/apps/42/${FILENAME}",
            "library_capsule":"%2e%2e/%2E%2E/%2e%2e/%2e%2e/evil.jpg"}}]}}"#;
        let urls = cover_urls(&Source::default(), answer.as_bytes()).unwrap();
        for url in urls.values() {
            let path = reqwest::Url::parse(url).unwrap().path().to_string();
            assert!(
                path.starts_with("/store_item_assets/steam/apps/42/"),
                "{url} resolves to {path}"
            );
        }
    }

    #[test]
    fn the_request_names_every_app_and_asks_for_assets() {
        let url = items_url(&Source::default(), &[1, 2]);
        assert!(
            url.starts_with("https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json=%7B")
        );
        let json = url.split("input_json=").nth(1).unwrap();
        let decoded: String = {
            let bytes = json.as_bytes();
            let mut out = Vec::new();
            let mut i = 0;
            while i < bytes.len() {
                if bytes[i] == b'%' {
                    out.push(u8::from_str_radix(&json[i + 1..i + 3], 16).unwrap());
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            String::from_utf8(out).unwrap()
        };
        let input: serde_json::Value = serde_json::from_str(&decoded).unwrap();
        assert_eq!(input["ids"][1]["appid"], 2);
        assert_eq!(input["data_request"]["include_assets"], true);
    }
}
