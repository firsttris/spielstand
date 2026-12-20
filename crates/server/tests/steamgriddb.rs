//! SteamGridDB as the second source of covers, against a stand-in for its API and CDN.

mod common;

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    extract::{Path, Request},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use common::{TestServer, start_with, version};
use reqwest::Method;
use serde_json::{Value, json};
use spielstand_server::covers::{self, sgdb::Source};

const KEY: &str = "0123456789abcdef0123456789abcdef";
const ZELDA: &str = "Switch 0100F2C0115B6000";
const UNNAMED: &str = "Switch 0100000000099000";

fn png(n: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.push(n);
    bytes
}

/// Every request the stand-in saw: path and query, and the Authorization header.
type Seen = Arc<Mutex<Vec<(String, Option<String>)>>>;

/// SteamGridDB as the tests need it. Its API lives under `/api/v2`, its pictures under
/// `/grid` and `/thumb`. A request with another key than [`KEY`] is refused; `/flaky` answers 429.
async fn fake_steamgriddb() -> (Source, Seen) {
    let seen: Seen = Arc::default();
    let log = seen.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let cdn = url.clone();
    let app = Router::new()
        .route("/api/v2/search/autocomplete/{name}", get(search))
        .route(
            "/api/v2/grids/{platform}/{id}",
            get(move |path, req| grids(cdn.clone(), path, req)),
        )
        .route(
            "/grid/{file}",
            get(|Path(f): Path<String>| async move { picture(&f) }),
        )
        .route(
            "/thumb/{file}",
            get(|Path(f): Path<String>| async move { picture(&f) }),
        )
        .layer(axum::middleware::from_fn(
            move |req: Request, next: axum::middleware::Next| {
                let log = log.clone();
                async move {
                    let auth = req
                        .headers()
                        .get("authorization")
                        .map(|v| v.to_str().unwrap().to_string());
                    let path = req.uri().to_string();
                    log.lock().unwrap().push((path.clone(), auth.clone()));
                    if path.starts_with("/api/") && auth.as_deref() != Some(&format!("Bearer {KEY}")) {
                        return (
                            StatusCode::UNAUTHORIZED,
                            r#"{"success":false,"errors":["Invalid key"]}"#,
                        )
                            .into_response();
                    }
                    next.run(req).await
                }
            },
        ));
    tokio::spawn(axum::serve(listener, app).into_future());
    (
        Source {
            api: format!("{url}/api/v2"),
            cdn: url,
        },
        seen,
    )
}

fn ok(data: Value) -> Response {
    axum::Json(json!({ "success": true, "data": data })).into_response()
}

async fn search(Path(name): Path<String>) -> Response {
    let hit = |id: u64, name: &str| json!({ "id": id, "name": name, "types": [], "verified": true, "release_date": 1683849600 });
    match name.as_str() {
        "The Legend of Zelda: Tears of the Kingdom" => ok(json!([
            hit(7, "The Legend of Zelda: Tears of the Kingdom"),
            hit(8, "The Legend of Zelda: Tears of the Kingdom – Fan Art"),
        ])),
        "DOOM" => ok(json!([hit(20, "DOOM"), hit(21, "Doom"), hit(22, "DOOM Eternal")])),
        "Flaky" => StatusCode::TOO_MANY_REQUESTS.into_response(),
        _ => ok(json!([])),
    }
}

async fn grids(cdn: String, Path((platform, id)): Path<(String, u64)>, req: Request) -> Response {
    let query = req.uri().query().unwrap_or_default().to_string();
    assert!(query.contains("dimensions=600x900"), "{query}");
    let grid = |id: u64| json!({ "id": id, "url": format!("{cdn}/grid/{id}.png"), "thumb": format!("{cdn}/thumb/{id}.png"), "width": 600, "height": 900 });
    match (platform.as_str(), id) {
        ("steam", 413150) => ok(json!([grid(41)])),
        ("game", 7) => ok(json!([grid(71), grid(72)])),
        ("game", 20) => ok(json!([
            grid(201),
            { "id": 666, "url": "https://evil.example/x.png", "thumb": "https://evil.example/t.png", "width": 600, "height": 900 },
        ])),
        _ => (
            StatusCode::NOT_FOUND,
            r#"{"success":false,"errors":["Game not found"]}"#,
        )
            .into_response(),
    }
}

fn picture(file: &str) -> Response {
    let n: u8 = file
        .trim_end_matches(".png")
        .parse::<u64>()
        .map_or(0, |n| (n % 250) as u8);
    png(n).into_response()
}

async fn server(source: Source, covers_on: bool) -> TestServer {
    let manifest = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        manifest.path(),
        "Hades:\n  steam:\n    id: 1145360\nStardew Valley:\n  steam:\n    id: 413150\n",
    )
    .unwrap();
    let ids = manifest.path().to_str().unwrap().to_string();
    let s = start_with(|settings| {
        settings.covers = covers_on;
        settings.steam_ids = ids;
        settings.steamgriddb = source;
    })
    .await;
    covers::refresh_ids(&s.state).await.unwrap();
    let a = s.pair("zentrale").await;
    for game in ["Hades", "Stardew Valley", ZELDA, UNNAMED, "DOOM", "Pixel Quest"] {
        let (v, blob) = version(s.dir.path(), game, "one", None);
        s.upload_ok(&a, &v, &blob).await;
    }
    s.state.switch_titles.write().unwrap().insert(
        "0100F2C0115B6000".into(),
        "The Legend of Zelda: Tears of the Kingdom".into(),
    );
    // Steam: Hades has a cover, Stardew Valley none.
    {
        let mut catalog = s.state.covers.write().unwrap();
        catalog.files.insert(1145360, "1145360.jpg".into());
        catalog.misses.insert(413150, 1);
    }
    s
}

async fn json_of(res: reqwest::Response) -> Value {
    let status = res.status();
    let text = res.text().await.unwrap();
    assert!(status.is_success(), "{status}: {text}");
    serde_json::from_str(&text).unwrap()
}

async fn put_key(s: &TestServer, key: &str) -> reqwest::Response {
    s.admin(Method::PUT, "/api/settings/steamgriddb")
        .json(&json!({ "key": key }))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn covers_come_from_steamgriddb_for_what_steam_lacks_and_only_on_a_sure_match() {
    let (source, seen) = fake_steamgriddb().await;
    let s = server(source, true).await;
    let http = covers::sgdb::client();

    // Without a key nothing changes from before: SteamGridDB is not asked.
    assert_eq!(covers::fetch_sgdb_due(&s.state, &http).await.unwrap(), 0);
    assert!(seen.lock().unwrap().is_empty());
    let status = json_of(
        s.admin(Method::GET, "/api/settings/steamgriddb")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        status,
        json!({ "key": "none", "enabled": true, "rejected": false })
    );

    let saved = json_of(put_key(&s, &format!("  {KEY} ")).await).await;
    assert_eq!(saved["key"], "saved");
    assert!(
        !saved.to_string().contains(KEY),
        "the key never goes back to the browser"
    );

    assert_eq!(covers::fetch_sgdb_due(&s.state, &http).await.unwrap(), 2);
    let catalog = s.state.covers.read().unwrap().clone();
    assert_eq!(catalog.file_of("Hades"), Some("1145360.jpg"), "Steam's stays");
    assert!(
        catalog.file_of("Stardew Valley").unwrap().ends_with("-41.png"),
        "by Steam id"
    );
    assert!(
        catalog.file_of(ZELDA).unwrap().ends_with("-71.png"),
        "by its name"
    );
    assert_eq!(
        catalog.file_of("DOOM"),
        None,
        "two games are called DOOM: the tile stays"
    );
    assert_eq!(catalog.file_of("Pixel Quest"), None);
    assert_eq!(catalog.file_of(UNNAMED), None);
    assert!(catalog.sgdb_misses.contains_key("DOOM"));
    assert!(!catalog.sgdb_misses.contains_key(UNNAMED), "never asked");

    {
        let seen = seen.lock().unwrap();
        assert!(
            seen.iter().all(|(path, _)| !path.contains("0100")),
            "title ids are never searched"
        );
        assert!(
            seen.iter().all(|(path, _)| !path.contains("Hades")),
            "Steam had it"
        );
        for (path, auth) in seen.iter() {
            let api = path.starts_with("/api/");
            assert_eq!(auth.is_some(), api, "the key goes to the API only: {path}");
        }
    }

    // Misses are remembered: the next round asks nothing.
    let asked = seen.lock().unwrap().len();
    assert_eq!(covers::fetch_sgdb_due(&s.state, &http).await.unwrap(), 0);
    assert_eq!(seen.lock().unwrap().len(), asked);

    // The web UI sees where each cover comes from, and the picture comes from this server.
    let zelda = s
        .detail(&format!("/api/games/{}", ZELDA.replace(' ', "%20")))
        .await;
    assert_eq!(zelda["coverOrigin"], "steamGridDb");
    let res = s
        .admin(
            Method::GET,
            &format!("/api/games/{}/cover", ZELDA.replace(' ', "%20")),
        )
        .send()
        .await
        .unwrap();
    assert_eq!(res.headers()["content-type"], "image/png");
    assert_eq!(res.bytes().await.unwrap().as_ref(), png(71));

    // A restarted server knows all of it without asking anyone.
    let reloaded = covers::store::load(&s.state.settings.data_dir).await;
    assert_eq!(reloaded.games, catalog.games);
    assert_eq!(reloaded.sgdb_misses, catalog.sgdb_misses);
}

#[tokio::test]
async fn a_refused_key_stops_the_fetch_until_it_changes_and_429_is_tried_again() {
    let (source, seen) = fake_steamgriddb().await;
    let s = server(source, true).await;
    let http = covers::sgdb::client();
    put_key(&s, "wrong-key").await;

    assert_eq!(covers::fetch_sgdb_due(&s.state, &http).await.unwrap(), 0);
    assert_eq!(seen.lock().unwrap().len(), 1, "stopped at the first refusal");
    assert!(
        s.state.covers.read().unwrap().sgdb_misses.is_empty(),
        "no misses for a bad key"
    );
    let status = json_of(
        s.admin(Method::GET, "/api/settings/steamgriddb")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status["rejected"], true);
    assert_eq!(covers::fetch_sgdb_due(&s.state, &http).await.unwrap(), 0);
    assert_eq!(seen.lock().unwrap().len(), 1, "not asked again with the same key");

    let status = json_of(put_key(&s, KEY).await).await;
    assert_eq!(status["rejected"], false);

    // 429 is not a miss: the game is asked again next round.
    let a = s.pair("zweite").await;
    let (v, blob) = version(s.dir.path(), "Flaky", "one", None);
    s.upload_ok(&a, &v, &blob).await;
    let round = covers::fetch_sgdb_due(&s.state, &http).await;
    assert!(round.is_err(), "429 ends the round");
    assert!(!s.state.covers.read().unwrap().sgdb_misses.contains_key("Flaky"));

    let removed = json_of(
        s.admin(Method::DELETE, "/api/settings/steamgriddb")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(removed["key"], "none");
    assert_eq!(put_key(&s, "two words").await.status(), 400);
}

#[expect(clippy::too_many_lines, reason = "one scenario told from start to end")]
#[tokio::test]
async fn a_cover_chosen_by_hand_comes_through_the_server_and_stays() {
    let (source, seen) = fake_steamgriddb().await;
    let s = server(source, true).await;
    let doom = "/api/games/DOOM";

    // No key: the picker says so.
    let res = s
        .admin(Method::GET, "/api/covers/search?q=DOOM")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 409);
    put_key(&s, KEY).await;

    let hits = json_of(
        s.admin(Method::GET, "/api/covers/search?q=DOOM")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(hits.as_array().unwrap().len(), 3);
    assert_eq!(
        hits[0],
        json!({ "id": 20, "name": "DOOM", "year": 2023, "verified": true })
    );
    let options = json_of(
        s.admin(Method::GET, "/api/covers/games/20/options")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(
        options,
        json!([{ "id": 201, "width": 600, "height": 900 }]),
        "a picture on another host is left out"
    );

    let thumb = s
        .admin(Method::GET, "/api/covers/thumbs/201")
        .send()
        .await
        .unwrap();
    assert_eq!(thumb.status(), 200);
    assert_eq!(thumb.headers()["content-type"], "image/png");
    assert!(
        thumb.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert_eq!(thumb.bytes().await.unwrap().as_ref(), png(201));
    for never_listed in ["/api/covers/thumbs/666", "/api/covers/thumbs/999"] {
        assert_eq!(
            s.admin(Method::GET, never_listed).send().await.unwrap().status(),
            404
        );
    }

    let choose = |choice: Value| {
        s.admin(Method::PUT, &format!("{doom}/cover"))
            .json(&choice)
            .send()
    };
    assert!(
        choose(json!({ "kind": "grid", "grid": 201 }))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let detail = s.detail(doom).await;
    assert_eq!(detail["coverOrigin"], "chosen");
    let tag = detail["cover"].as_str().unwrap().to_string();
    let picture = s
        .admin(Method::GET, &format!("{doom}/cover"))
        .send()
        .await
        .unwrap();
    assert_eq!(picture.bytes().await.unwrap().as_ref(), png(201));

    // The automatic fetch never replaces it, even when the miss is due again.
    s.state.covers.write().unwrap().sgdb_misses.clear();
    covers::fetch_sgdb_due(&s.state, &covers::sgdb::client())
        .await
        .unwrap();
    assert_eq!(s.detail(doom).await["cover"], tag.as_str());

    // Removed: the tile, its file gone, and the automatic fetch leaves the game alone.
    assert!(
        choose(json!({ "kind": "none" }))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    let detail = s.detail(doom).await;
    assert_eq!(
        (detail["cover"].clone(), detail["coverOrigin"].clone()),
        (Value::Null, json!("removed"))
    );
    assert_eq!(
        s.admin(Method::GET, &format!("{doom}/cover"))
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert!(
        !covers::store::covers_dir(&s.state.settings.data_dir)
            .join(&tag)
            .exists()
    );

    // Automatic again: DOOM is ambiguous, so the tile stays, but it was asked.
    let asked = seen.lock().unwrap().len();
    assert!(
        choose(json!({ "kind": "automatic" }))
            .await
            .unwrap()
            .status()
            .is_success()
    );
    covers::fetch_sgdb_due(&s.state, &covers::sgdb::client())
        .await
        .unwrap();
    assert!(seen.lock().unwrap().len() > asked);
    assert_eq!(s.detail(doom).await["coverOrigin"], "none");

    // Only games the server knows, and only grids the picker listed.
    let unknown = s
        .admin(Method::PUT, "/api/games/Nobody/cover")
        .json(&json!({ "kind": "none" }))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);
    assert_eq!(
        choose(json!({ "kind": "grid", "grid": 666 }))
            .await
            .unwrap()
            .status(),
        404
    );
}

#[tokio::test]
async fn with_covers_switched_off_steamgriddb_is_never_asked() {
    let (source, seen) = fake_steamgriddb().await;
    let s = server(source, false).await;
    put_key(&s, KEY).await;
    let status = json_of(
        s.admin(Method::GET, "/api/settings/steamgriddb")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status["enabled"], false);
    assert_eq!(
        s.admin(Method::GET, "/api/covers/search?q=DOOM")
            .send()
            .await
            .unwrap()
            .status(),
        409
    );
    assert_eq!(
        s.admin(Method::GET, "/api/covers/thumbs/1")
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    // Removing a cover needs no network and still works.
    let res = s
        .admin(Method::PUT, "/api/games/DOOM/cover")
        .json(&json!({ "kind": "none" }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_key_from_the_environment_is_changed_only_there() {
    let (source, _) = fake_steamgriddb().await;
    let s = start_with(|settings| {
        settings.steamgriddb = source;
        settings.steamgriddb_key = Some(KEY.parse().unwrap());
    })
    .await;
    let status = json_of(
        s.admin(Method::GET, "/api/settings/steamgriddb")
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(status["key"], "environment");
    assert_eq!(put_key(&s, "other").await.status(), 409);
    let res = s
        .admin(Method::DELETE, "/api/settings/steamgriddb")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 409);
    assert!(
        !format!("{:?}", s.state.settings).contains(KEY),
        "never in debug output or logs"
    );
}

#[tokio::test]
async fn a_cover_chosen_while_the_automatic_fetch_runs_keeps_its_picture() {
    let (source, _) = fake_steamgriddb().await;
    let s = server(source, true).await;
    put_key(&s, KEY).await;
    let zelda = format!("/api/games/{}", ZELDA.replace(' ', "%20"));
    // The picker lists the game's covers; the first is the one the automatic fetch takes too.
    json_of(
        s.admin(Method::GET, "/api/covers/games/7/options")
            .send()
            .await
            .unwrap(),
    )
    .await;

    let http = covers::sgdb::client();
    let choose_meanwhile = async {
        // The round has started and knows which games are due; it has not reached this one.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let res = s
            .admin(Method::PUT, &format!("{zelda}/cover"))
            .json(&json!({ "kind": "grid", "grid": 71 }))
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success());
    };
    let (round, ()) = tokio::join!(covers::fetch_sgdb_due(&s.state, &http), choose_meanwhile);
    round.unwrap();

    assert_eq!(s.detail(&zelda).await["coverOrigin"], "chosen");
    let picture = s
        .admin(Method::GET, &format!("{zelda}/cover"))
        .send()
        .await
        .unwrap();
    assert_eq!(picture.status(), 200, "the chosen picture is still there");
    assert_eq!(picture.bytes().await.unwrap().as_ref(), png(71));
}
