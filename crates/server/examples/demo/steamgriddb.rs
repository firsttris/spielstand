//! A stand-in for SteamGridDB (and an empty Steam), served by the demo itself: the demo and the
//! end-to-end tests never go online and need no real key. Its covers are drawn here as small
//! PNG posters, since the server stores only pictures a browser shows (no SVG).
//!
//! Zelda's name has exactly one match, so the automatic fetch takes it once a key is entered;
//! two games are called "Pixel Quest", so that one keeps its tile until a cover is chosen.

use axum::{
    Json, Router,
    extract::Path,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::{Value, json};
use spielstand_server::covers::{fetch, sgdb};

/// A cover: its grid id and two colours.
type Cover = (u64, [u8; 3], [u8; 3]);

/// SteamGridDB game id, name, release (seconds), covers.
const GAMES: &[(u64, &str, i64, &[Cover])] = &[
    (
        1,
        "The Legend of Zelda: Tears of the Kingdom",
        1_683_849_600,
        &[
            (11, [0x1d, 0x3b, 0x2a], [0xc8, 0xb0, 0x5a]),
            (12, [0x10, 0x24, 0x40], [0x6f, 0xb6, 0xd8]),
        ],
    ),
    (
        2,
        "Pixel Quest",
        1_561_939_200,
        &[
            (21, [0x2a, 0x12, 0x36], [0xe0, 0x6c, 0xc4]),
            (22, [0x14, 0x14, 0x1c], [0x8f, 0xd1, 0x6a]),
            (23, [0x3b, 0x1c, 0x10], [0xf2, 0xa1, 0x3c]),
        ],
    ),
    (
        3,
        "Pixel Quest",
        1_656_633_600,
        &[(31, [0x12, 0x2e, 0x3c], [0x5a, 0xd8, 0xc8])],
    ),
];

/// Starts the stand-in; returns where the server finds Steam and SteamGridDB.
pub async fn serve() -> anyhow::Result<(fetch::Source, sgdb::Source)> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}", listener.local_addr()?);
    let cdn = url.clone();
    let app = Router::new()
        .route(
            "/IStoreBrowseService/GetItems/v1/",
            get(|| async { Json(json!({ "response": { "store_items": [] } })) }),
        )
        .route("/api/v2/search/autocomplete/{name}", get(search))
        .route(
            "/api/v2/grids/{platform}/{id}",
            get(move |Path((platform, id)): Path<(String, u64)>| {
                let cdn = cdn.clone();
                async move { grids(&cdn, &platform, id) }
            }),
        )
        .route(
            "/grid/{file}",
            get(|Path(f): Path<String>| async move { poster(&f, 300, 450) }),
        )
        .route(
            "/thumb/{file}",
            get(|Path(f): Path<String>| async move { poster(&f, 100, 150) }),
        );
    tokio::spawn(axum::serve(listener, app).into_future());
    Ok((
        fetch::Source {
            api: url.clone(),
            cdn: url.clone(),
        },
        sgdb::Source {
            api: format!("{url}/api/v2"),
            cdn: url,
        },
    ))
}

fn ok(data: Value) -> Response {
    Json(json!({ "success": true, "data": data })).into_response()
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "success": false, "errors": ["Game not found"] })),
    )
        .into_response()
}

/// Every game whose name contains the words searched for, as SteamGridDB's suggestions do.
async fn search(Path(term): Path<String>) -> Response {
    let term = term.to_lowercase();
    ok(GAMES
        .iter()
        .filter(|(_, name, _, _)| {
            let name = name.to_lowercase();
            term.split_whitespace().all(|w| name.contains(w))
        })
        .map(|(id, name, released, _)| {
            json!({ "id": id, "name": name, "types": [], "verified": true, "release_date": released })
        })
        .collect())
}

fn grids(cdn: &str, platform: &str, id: u64) -> Response {
    let Some((_, _, _, covers)) = GAMES.iter().find(|g| platform == "game" && g.0 == id) else {
        return not_found();
    };
    ok(covers
        .iter()
        .map(|(grid, _, _)| {
            json!({
                "id": grid, "width": 600, "height": 900, "style": "alternate",
                "url": format!("{cdn}/grid/{grid}.png"), "thumb": format!("{cdn}/thumb/{grid}.png"),
            })
        })
        .collect())
}

fn poster(file: &str, width: u32, height: u32) -> Response {
    let grid: u64 = file.trim_end_matches(".png").parse().unwrap_or(0);
    let colours = GAMES
        .iter()
        .flat_map(|(_, _, _, covers)| covers.iter())
        .find(|(id, _, _)| *id == grid);
    match colours {
        Some((_, dark, light)) => (
            [(axum::http::header::CONTENT_TYPE, "image/png")],
            png::draw(width, height, *dark, *light),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A tiny PNG writer: RGB, unfiltered rows, deflate in stored blocks. Enough for a poster.
mod png {
    pub fn draw(width: u32, height: u32, dark: [u8; 3], light: [u8; 3]) -> Vec<u8> {
        let mut raw = Vec::with_capacity(((width * 3 + 1) * height) as usize);
        for y in 0..height {
            raw.push(0); // no filter
            let t = y as f32 / height as f32;
            let band = (height * 3 / 5..height * 3 / 5 + height / 40).contains(&y);
            for x in 0..width {
                let circle = {
                    let (dx, dy) = (x as f32 - width as f32 * 0.72, y as f32 - height as f32 * 0.25);
                    dx * dx + dy * dy < (width as f32 * 0.22).powi(2)
                };
                for c in 0..3 {
                    let mixed = light[c] as f32 * (1.0 - t) + dark[c] as f32 * t;
                    raw.push(match (band && x < width / 3, circle) {
                        (true, _) => light[c],
                        (_, true) => (mixed * 0.7) as u8,
                        _ => mixed as u8,
                    });
                }
            }
        }
        let mut header = width.to_be_bytes().to_vec();
        header.extend(height.to_be_bytes());
        header.extend([8, 2, 0, 0, 0]); // 8 bits, RGB
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut out, b"IHDR", &header);
        chunk(&mut out, b"IDAT", &zlib_stored(&raw));
        chunk(&mut out, b"IEND", &[]);
        out
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(kind);
        out.extend(data);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    }

    fn zlib_stored(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x78, 0x01];
        let blocks: Vec<&[u8]> = data.chunks(65_535).collect();
        for (i, block) in blocks.iter().enumerate() {
            out.push(u8::from(i + 1 == blocks.len()));
            let len = block.len() as u16;
            out.extend(len.to_le_bytes());
            out.extend((!len).to_le_bytes());
            out.extend(*block);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + byte as u32) % 65_521;
            b = (b + a) % 65_521;
        }
        out.extend(((b << 16) | a).to_be_bytes());
        out
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &byte in data {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
}
