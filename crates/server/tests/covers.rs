mod common;

use axum::{Router, extract::Query, routing::get};
use common::{start_with, version};
use reqwest::Method;
use spielstand_server::covers::{self, fetch::Source};

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F'];

/// A stand-in for Steam: Hades has a cover in a hash folder, Celeste's capsule is gone (404),
/// Stardew Valley has no library art at all.
async fn fake_steam() -> (Source, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = calls.clone();
    let app = Router::new()
        .route(
            "/IStoreBrowseService/GetItems/v1/",
            get(
                move |Query(q): Query<std::collections::HashMap<String, String>>| {
                    counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    async move {
                        let input: serde_json::Value = serde_json::from_str(&q["input_json"]).unwrap();
                        let items: Vec<_> = input["ids"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|id| {
                                let app = id["appid"].as_u64().unwrap();
                                let capsule = match app {
                                    1145360 => Some("abc/library_capsule_2x.jpg"),
                                    504230 => Some("library_600x900_2x.jpg"),
                                    _ => None,
                                };
                                serde_json::json!({ "appid": app, "assets": {
                                    "asset_url_format": format!("steam/apps/{app}/${{FILENAME}}?t=1"),
                                    "library_capsule_2x": capsule,
                                }})
                            })
                            .collect();
                        axum::Json(serde_json::json!({ "response": { "store_items": items } }))
                    }
                },
            ),
        )
        .route(
            "/store_item_assets/steam/apps/1145360/abc/library_capsule_2x.jpg",
            get(|| async { JPEG }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());
    (
        Source {
            api: url.clone(),
            cdn: url,
        },
        calls,
    )
}

#[tokio::test]
async fn covers_are_fetched_once_kept_on_disk_and_served_by_the_server() {
    let manifest = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        manifest.path(),
        "Hades:\n  steam:\n    id: 1145360\nCeleste:\n  steam:\n    id: 504230\nStardew Valley:\n  steam:\n    id: 413150\n",
    )
    .unwrap();
    let (steam, calls) = fake_steam().await;
    let source = manifest.path().to_str().unwrap().to_string();
    let s = start_with(|settings| {
        settings.steam_ids = source;
        settings.steam = steam;
    })
    .await;
    let a = s.pair("zentrale").await;
    for game in ["Hades", "Celeste", "Stardew Valley", "Pixel Quest"] {
        let (v, blob) = version(s.dir.path(), game, "one", None);
        s.upload_ok(&a, &v, &blob).await;
    }

    assert_eq!(covers::refresh_ids(&s.state).await.unwrap(), 3);
    let http = covers::fetch::client();
    assert_eq!(covers::fetch_due(&s.state, &http).await.unwrap(), 1);
    // Misses are remembered: the next round asks Steam nothing.
    assert_eq!(covers::fetch_due(&s.state, &http).await.unwrap(), 0);
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);

    let games: serde_json::Value = s
        .admin(Method::GET, "/api/games")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let cover = |id: &str| games.as_array().unwrap().iter().find(|g| g["id"] == id).unwrap()["cover"].clone();
    assert_eq!(cover("Hades"), "1145360.jpg");
    assert_eq!(cover("Celeste"), serde_json::Value::Null);
    assert_eq!(cover("Pixel Quest"), serde_json::Value::Null);

    let res = s
        .admin(Method::GET, "/api/games/Hades/cover")
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["content-type"], "image/jpeg");
    assert!(
        res.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert_eq!(res.bytes().await.unwrap().as_ref(), JPEG);
    let missing = s
        .admin(Method::GET, "/api/games/Celeste/cover")
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    let anonymous = s
        .http
        .get(format!("{}/api/games/Hades/cover", s.url))
        .send()
        .await
        .unwrap();
    assert_eq!(anonymous.status(), 401);

    // A restarted server knows its covers and misses without asking anyone.
    let reloaded = covers::store::load(&s.state.settings.data_dir).await;
    assert_eq!(reloaded, *s.state.covers.read().unwrap());
}

/// A cover Steam serves but that can never be stored (too large) must not stop every cover
/// after it: the app is a miss like one without art, and the next app still arrives.
#[tokio::test]
async fn a_cover_that_can_never_be_stored_does_not_block_the_others() {
    let app = Router::new()
        .route(
            "/IStoreBrowseService/GetItems/v1/",
            get(
                |Query(q): Query<std::collections::HashMap<String, String>>| async move {
                    let input: serde_json::Value = serde_json::from_str(&q["input_json"]).unwrap();
                    let items: Vec<_> = input["ids"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|id| {
                            let app = id["appid"].as_u64().unwrap();
                            serde_json::json!({ "appid": app, "assets": {
                                "asset_url_format": format!("steam/apps/{app}/${{FILENAME}}"),
                                "library_capsule_2x": "cover.jpg",
                            }})
                        })
                        .collect();
                    axum::Json(serde_json::json!({ "response": { "store_items": items } }))
                },
            ),
        )
        .route(
            "/store_item_assets/steam/apps/100/cover.jpg",
            get(|| async {
                let mut huge = JPEG.to_vec();
                huge.resize(covers::store::MAX_COVER + 1, 0);
                huge
            }),
        )
        .route(
            "/store_item_assets/steam/apps/200/cover.jpg",
            get(|| async { JPEG }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(axum::serve(listener, app).into_future());

    let manifest = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        manifest.path(),
        "Huge:\n  steam:\n    id: 100\nSmall:\n  steam:\n    id: 200\n",
    )
    .unwrap();
    let source = manifest.path().to_str().unwrap().to_string();
    let s = start_with(|settings| {
        settings.steam_ids = source;
        settings.steam = Source {
            api: url.clone(),
            cdn: url,
        };
    })
    .await;
    let a = s.pair("zentrale").await;
    for game in ["Huge", "Small"] {
        let (v, blob) = version(s.dir.path(), game, "one", None);
        s.upload_ok(&a, &v, &blob).await;
    }
    covers::refresh_ids(&s.state).await.unwrap();
    let http = covers::fetch::client();
    for _ in 0..2 {
        let _ = covers::fetch_due(&s.state, &http).await;
    }
    let catalog = s.state.covers.read().unwrap().clone();
    assert_eq!(catalog.file_of("Small"), Some("200.jpg"));
    assert!(catalog.misses.contains_key(&100));
}
