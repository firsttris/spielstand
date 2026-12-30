#![allow(dead_code)]

pub mod mirror;

use std::path::Path;

use chrono::Utc;
use spielstand_core::pack::{self, Source};
use spielstand_protocol::{
    PairRequest, PairResponse, PreviousPairing, Trigger, UploadOutcome, VersionMeta, paths,
};
use spielstand_server::{AppState, Settings, framing, router};

/// The admin's.
pub const PASSWORD: &str = "correct horse";

pub struct TestServer {
    pub url: String,
    pub state: AppState,
    pub http: reqwest::Client,
    pub dir: tempfile::TempDir,
    pub cookie: String,
}

pub async fn start() -> TestServer {
    start_with(|_| {}).await
}

pub async fn start_with(configure: impl FnOnce(&mut Settings)) -> TestServer {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::for_tests(dir.path().join("data"));
    configure(&mut settings);
    let state = AppState::open(settings).await.unwrap();
    tokio::fs::create_dir_all(state.settings.tmp_dir()).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = router(state.clone()).into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(axum::serve(listener, app).into_future());
    // The answers as the server sends them: Ludusavi turns on reqwest's gzip, which unpacks them.
    let http = reqwest::Client::builder().no_gzip().build().unwrap();
    let res = http
        .post(format!("{url}/api/setup"))
        .header("x-spielstand-csrf", "1")
        .json(&serde_json::json!({ "password": PASSWORD }))
        .send()
        .await
        .unwrap();
    assert!(res.status().is_success());
    let cookie = res.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    TestServer {
        url,
        state,
        http,
        dir,
        cookie,
    }
}

pub struct TestAgent {
    pub device_id: String,
    pub token: String,
}

impl TestServer {
    pub fn admin(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.url))
            .header("cookie", &self.cookie)
            .header("x-spielstand-csrf", "1")
    }

    /// The web UI's view of a game (`/api/games/…`, the name encoded in `path`).
    pub async fn detail(&self, path: &str) -> serde_json::Value {
        self.admin(reqwest::Method::GET, path)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    pub async fn pair(&self, name: &str) -> TestAgent {
        self.pair_again(name, None).await
    }

    /// Pairs with a new code, handing in the pairing the device already has.
    pub async fn pair_again(&self, name: &str, previous: Option<PreviousPairing>) -> TestAgent {
        let code = self.pair_code().await;
        self.pair_with(&code, name, previous).await
    }

    pub async fn pair_code(&self) -> String {
        let code: serde_json::Value = self
            .admin(reqwest::Method::POST, "/api/pair-codes")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        code["code"].as_str().unwrap().to_string()
    }

    pub async fn pair_with(&self, code: &str, name: &str, previous: Option<PreviousPairing>) -> TestAgent {
        let req = PairRequest {
            code: code.into(),
            name: name.into(),
            hostname: name.into(),
            os: "linux".into(),
            agent_version: "test".into(),
            previous,
        };
        let res: PairResponse = self
            .http
            .post(format!("{}{}", self.url, paths::PAIR))
            .json(&req)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        TestAgent {
            device_id: res.device_id,
            token: res.token,
        }
    }

    pub fn agent(&self, agent: &TestAgent, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.url))
            .bearer_auth(&agent.token)
    }

    pub async fn upload(&self, agent: &TestAgent, meta: &VersionMeta, blob: &Path) -> reqwest::Response {
        let mut body = framing::encode_prefix(&serde_json::to_vec(meta).unwrap());
        body.extend(std::fs::read(blob).unwrap());
        self.agent(agent, reqwest::Method::POST, paths::VERSIONS)
            .body(body)
            .send()
            .await
            .unwrap()
    }

    pub async fn upload_ok(&self, agent: &TestAgent, meta: &VersionMeta, blob: &Path) -> UploadOutcome {
        let res = self.upload(agent, meta, blob).await;
        assert!(
            res.status().is_success(),
            "upload failed: {}",
            res.text().await.unwrap()
        );
        res.json().await.unwrap()
    }
}

/// What the web UI showed of a game: the head and the open branches, as it sends them back.
pub fn seen(detail: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "head": detail["head"], "openBranches": detail["openBranches"] })
}

/// Packs one save file with the given content into a version of `game`.
pub fn version(
    dir: &Path,
    game: &str,
    content: &str,
    parent: Option<&str>,
) -> (VersionMeta, std::path::PathBuf) {
    version_files(dir, game, &[("save.dat", content)], parent, Some(60))
}

/// Packs save files (name, content) under `<home>/.local/share/G/` into a version of `game`.
pub fn version_files(
    dir: &Path,
    game: &str,
    files: &[(&str, &str)],
    parent: Option<&str>,
    session_seconds: Option<u64>,
) -> (VersionMeta, std::path::PathBuf) {
    let id = spielstand_core::new_version_id(Utc::now());
    let work = dir.join(&id);
    std::fs::create_dir_all(&work).unwrap();
    let sources: Vec<Source> = files
        .iter()
        .map(|(name, content)| {
            let path = work.join(name);
            std::fs::write(&path, content).unwrap();
            Source {
                portable: format!("<home>/.local/share/G/{name}"),
                path,
            }
        })
        .collect();
    let blob = dir.join(format!("{id}.tar.zst"));
    let packed = pack::pack(&sources, &blob).unwrap();
    let meta = VersionMeta {
        id,
        game: game.into(),
        parent: parent.map(str::to_string),
        device: String::new(),
        created_at: Utc::now(),
        trigger: Trigger::Session,
        session_seconds,
        content_hash: packed.content_hash,
        blob_sha256: packed.blob_sha256,
        blob_size: packed.blob_size,
        files: packed.files,
        prefix: None,
        title: None,
        merged_from: None,
    };
    (meta, blob)
}
