#![allow(dead_code)]

pub mod cli;
pub mod front;
#[cfg(unix)]
pub mod wine;

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use spielstand_agent::{
    Agent, Choice, Ui,
    client::Client,
    config::{AgentConfig, Dirs},
    engine::{Dies, FakeScanner, Scanner},
    settings::Sources,
    store::Store,
};
use spielstand_core::portable::Anchors;
use spielstand_protocol::{FileEntry, PairRequest};
use spielstand_server::{AppState, Settings, router};

pub const GAME: &str = "Elden Ring";

pub struct Server {
    pub url: String,
    pub state: AppState,
    pub cookie: String,
    pub dir: tempfile::TempDir,
    /// What fails for which PC (path and token) while everything else works, as behind a proxy that
    /// limits the size of a request.
    refused: Refused,
}

type Refused = Arc<Mutex<BTreeSet<(&'static str, String)>>>;

async fn refuse(
    axum::extract::State(refused): axum::extract::State<Refused>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let token = request
        .headers()
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "));
    let is_refused = request.method() == axum::http::Method::POST
        && token.is_some_and(|token| {
            let refused = refused.lock().unwrap();
            let is_meant = |(path, t): &(&str, String)| *path == request.uri().path() && t == token;
            refused.iter().any(is_meant)
        });
    if is_refused {
        // With a body left unread the server closes the connection, and the agent's next request can be
        // on its way there already.
        let _ = axum::body::to_bytes(request.into_body(), usize::MAX).await;
        return axum::response::IntoResponse::into_response(axum::http::StatusCode::PAYLOAD_TOO_LARGE);
    }
    next.run(request).await
}

pub async fn server() -> Server {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::open(Settings::for_tests(dir.path().join("server")))
        .await
        .unwrap();
    tokio::fs::create_dir_all(state.settings.tmp_dir()).await.unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let refused = Refused::default();
    let app = router(state.clone()).layer(axum::middleware::from_fn_with_state(refused.clone(), refuse));
    tokio::spawn(axum::serve(listener, app).into_future());
    let res = reqwest::Client::new()
        .post(format!("{url}/api/setup"))
        .header("x-spielstand-csrf", "1")
        .json(&serde_json::json!({ "password": "correct horse" }))
        .send()
        .await
        .unwrap();
    let cookie = res.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    Server {
        url,
        state,
        cookie,
        dir,
        refused,
    }
}

/// Answers conflict questions from a script; `NoAnswer` once it runs out.
#[derive(Default)]
pub struct Scripted {
    pub answers: Mutex<VecDeque<Choice>>,
    pub asked: Mutex<Vec<String>>,
    /// The other PC each question named.
    pub asked_about: Mutex<Vec<String>>,
    pub notices: Mutex<Vec<String>>,
}

#[async_trait]
impl Ui for Scripted {
    async fn ask_conflict(&self, game: &str, other: &str, _timeout: Duration) -> Choice {
        self.asked.lock().unwrap().push(game.to_string());
        self.asked_about.lock().unwrap().push(other.to_string());
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Choice::NoAnswer)
    }
    async fn warn_playing_elsewhere(&self, game: &str, device: &str) {
        self.notices.lock().unwrap().push(format!("{game} on {device}"));
    }
    async fn info(&self, title: &str, _body: &str) {
        self.notices.lock().unwrap().push(title.to_string());
    }
}

pub struct Pc {
    pub agent: Agent,
    pub ui: Arc<Scripted>,
    pub home: PathBuf,
    /// The folder of the game's saves, below the home.
    pub saves: PathBuf,
    /// Slot 1 is a file of the same name in this folder, for a game with saves in two places.
    pub second: Option<PathBuf>,
    pub server_url: String,
    /// When this PC's agents die, if its disk is a [`FakeScanner`] made by [`pc_with`].
    pub dies: Dies,
}

/// The looks for a game's saves during one load: when it is about to change the disk, and when
/// it changed every file but did not note that yet.
pub const STAGED: usize = 1;
pub const WRITTEN: usize = 4;

impl Pc {
    pub fn save_file(&self) -> PathBuf {
        self.home.join(&self.saves).join("ER0000.sl2")
    }

    pub fn write_save(&self, content: &str) {
        let f = self.save_file();
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, content).unwrap();
    }

    pub fn read_save(&self) -> Option<String> {
        std::fs::read_to_string(self.save_file()).ok()
    }

    /// Save slot `slot` (0 is [`Pc::save_file`]), for games that keep one file per slot.
    pub fn slot_file(&self, slot: usize) -> PathBuf {
        if let Some(second) = self.second.as_ref().filter(|_| slot == 1) {
            return self.home.join(second).join("ER0000.sl2");
        }
        self.save_file().with_file_name(format!("ER000{slot}.sl2"))
    }

    pub fn write_slot(&self, slot: usize, content: &str) {
        let f = self.slot_file(slot);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, content).unwrap();
    }

    /// A log the game writes next to its saves; `None`: there is none (any more).
    pub fn write_log(&self, content: Option<&str>) {
        let log = self.save_file().with_file_name("Player.log");
        match content {
            Some(content) => std::fs::write(log, content).unwrap(),
            None => drop(std::fs::remove_file(log)),
        }
    }

    /// Every save file of the game on this PC, by name; not its log.
    pub fn read_slots(&self) -> BTreeMap<String, String> {
        if self.second.is_some() {
            let read = |slot| {
                let content = std::fs::read_to_string(self.slot_file(slot)).ok()?;
                Some((format!("ER000{slot}.sl2"), content))
            };
            return (0..2).filter_map(read).collect();
        }
        let Ok(dir) = std::fs::read_dir(self.save_file().parent().unwrap()) else {
            return BTreeMap::new();
        };
        dir.map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_none_or(|e| e != "log"))
            .map(|p| {
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                (name, std::fs::read_to_string(&p).unwrap())
            })
            .collect()
    }

    /// The next load on this PC does not end: its process dies at `look` ([`STAGED`],
    /// [`WRITTEN`]). Says afterwards whether it did.
    pub fn cut_power_at(&self, look: usize) -> Arc<AtomicBool> {
        let (dirs, died) = (self.agent.dirs.clone(), Arc::new(AtomicBool::new(false)));
        let (mut looks, says) = (0, died.clone());
        *self.dies.lock().unwrap() = Some(Box::new(move || {
            looks += usize::from(!spielstand_agent::journal::games(&dirs).is_empty());
            looks == look && !says.swap(true, Ordering::SeqCst)
        }));
        died
    }

    pub fn power_is_back(&self) {
        *self.dies.lock().unwrap() = None;
    }

    /// The same PC, but the server can't be reached.
    pub fn offline(&self) -> Agent {
        offline(&self.agent)
    }

    /// The agent of another process on this PC (the launch wrapper, the command line): the same
    /// files and database, nothing else in common.
    pub async fn other_process(&self) -> Agent {
        let a = &self.agent;
        Agent::new(
            a.dirs.clone(),
            a.config.clone(),
            Store::open(&a.dirs.db()).await.unwrap(),
            Client::new(a.client.server(), a.client.token()),
            a.scanner.clone(),
            self.ui.clone(),
            a.sources.clone(),
        )
    }
}

/// `agent` without its server.
pub fn offline(agent: &Agent) -> Agent {
    let mut agent = agent.clone();
    agent.client = Client::new("http://127.0.0.1:9", &agent.config.token);
    agent
}

pub async fn pc(server: &Server, name: &str, steam_cloud: bool) -> Pc {
    pc_with(server, name, |home| {
        let mut games = BTreeMap::new();
        games.insert(GAME.to_string(), vec![home.join(".local/share/EldenRing")]);
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games,
            steam_cloud: if steam_cloud { vec![GAME.into()] } else { vec![] },
            ..Default::default()
        };
        (scanner, Sources::default())
    })
    .await
}

/// A PC with the game in a Wine prefix, where `folder` below the profile's documents has its saves.
#[cfg(unix)]
pub async fn pc_in_prefix(server: &Server, name: &str, folder: &str) -> Pc {
    let documents = "pfx/drive_c/users/steamuser/Documents";
    let pc = pc_with(server, name, |home| {
        make_prefix(&home.join("pfx"), &["steamuser"]);
        std::fs::create_dir_all(home.join(documents).join(folder)).unwrap();
        let scanner = FakeScanner {
            anchors: Anchors {
                home: home.to_path_buf(),
                roots: vec![],
                windows: None,
            },
            games: BTreeMap::from([(GAME.to_string(), vec![home.join(documents)])]),
            ..Default::default()
        };
        // Laufzeit says whose prefix it is.
        let library = home.join("laufzeit.json");
        let game = serde_json::json!({ "name": GAME, "prefix_path": home.join("pfx") });
        std::fs::write(&library, serde_json::json!({ "games": [game] }).to_string()).unwrap();
        let sources = Sources {
            laufzeit_configs: vec![library],
            ..Default::default()
        };
        (scanner, sources)
    })
    .await;
    let saves = Path::new(documents).join(folder);
    Pc { saves, ..pc }
}

/// A paired PC whose disk and outside programs `setup` describes, given its home folder.
pub async fn pc_with(server: &Server, name: &str, setup: impl FnOnce(&Path) -> (FakeScanner, Sources)) -> Pc {
    let dies = Dies::default();
    let pc = pc_with_scanner(server, name, |home| {
        let (mut scanner, sources) = setup(home);
        scanner.dies = dies.clone();
        (Arc::new(scanner) as Arc<dyn Scanner>, sources)
    })
    .await;
    Pc { dies, ..pc }
}

/// Like [`pc_with`], with any scanner (e.g. the fake disk with the Switch emulators added).
pub async fn pc_with_scanner(
    server: &Server,
    name: &str,
    setup: impl FnOnce(&Path) -> (Arc<dyn Scanner>, Sources),
) -> Pc {
    let http = reqwest::Client::new();
    let code: serde_json::Value = http
        .post(format!("{}/api/pair-codes", server.url))
        .header("cookie", &server.cookie)
        .header("x-spielstand-csrf", "1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let req = PairRequest {
        code: code["code"].as_str().unwrap().into(),
        name: name.into(),
        hostname: name.into(),
        os: "test".into(),
        agent_version: "test".into(),
        previous: None,
    };
    let paired = Client::pair(&server.url, &req).await.unwrap();
    let root = server.dir.path().join(name);
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let dirs = Dirs::under(&root);
    let config = AgentConfig {
        server: server.url.clone(),
        device_id: paired.device_id,
        token: paired.token.clone(),
        name: name.into(),
        restore_steam_cloud_games: false,
        question_seconds: 1,
    };
    let (scanner, sources) = setup(&home);
    let ui = Arc::new(Scripted::default());
    let agent = Agent::new(
        dirs,
        config,
        Store::open(&root.join("data/agent.db")).await.unwrap(),
        Client::new(&server.url, &paired.token),
        scanner,
        ui.clone(),
        sources,
    );
    Pc {
        agent,
        ui,
        home,
        second: None,
        saves: ".local/share/EldenRing".into(),
        server_url: server.url.clone(),
        dies: Dies::default(),
    }
}

/// Every save content the server holds for the game, across all versions a person can load.
pub async fn server_contents(server: &Server, game: &str) -> Vec<String> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT id FROM versions WHERE game = ? AND deleted_at IS NULL ORDER BY rowid")
            .bind(game)
            .fetch_all(&server.state.db)
            .await
            .unwrap();
    let mut out = vec![];
    for (id,) in rows {
        let meta = spielstand_server::versions::meta(&server.state.db, &id)
            .await
            .unwrap()
            .unwrap();
        let blob = spielstand_server::blobs::path(&server.state.settings.blobs_dir(), &meta.blob_sha256);
        for bytes in spielstand_core::pack::unpack(&blob, &meta.files)
            .unwrap()
            .into_values()
        {
            out.push(String::from_utf8(bytes).unwrap());
        }
    }
    out
}

pub fn exists(p: &Path) -> bool {
    p.exists()
}

impl Server {
    /// Whether uploads from `pc` go through; everything else does.
    pub fn accept_uploads(&self, pc: &Pc, accept: bool) {
        self.accept(spielstand_protocol::paths::VERSIONS, pc, accept);
    }

    /// Whether what `pc` posts to `path` goes through; everything else does.
    pub fn accept(&self, path: &'static str, pc: &Pc, accept: bool) {
        let meant = (path, pc.agent.config.token.clone());
        let mut refused = self.refused.lock().unwrap();
        match accept {
            true => refused.remove(&meant),
            false => refused.insert(meant),
        };
    }

    pub fn admin(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        reqwest::Client::new()
            .request(method, format!("{}{path}", self.url))
            .header("cookie", &self.cookie)
            .header("x-spielstand-csrf", "1")
    }

    /// Takes a proposed custom game over in the web UI, as its page lists it.
    pub async fn take_over(&self, name: &str) {
        let path = "/api/custom-games";
        let listed = self.admin(reqwest::Method::GET, path).send().await.unwrap();
        let listed: Vec<spielstand_protocol::CustomGameRow> = listed.json().await.unwrap();
        let shown = listed.iter().find(|row| row.game.name == name).unwrap();
        let path = format!("{path}/{}/take-over", name.replace(' ', "%20"));
        let request = self.admin(reqwest::Method::POST, &path);
        let changed_at = shown.changed_at;
        let request = request.json(&spielstand_protocol::TakeOverRequest { changed_at });
        assert!(request.send().await.unwrap().status().is_success());
    }

    /// Sets a game's mode in the web UI and lets `pcs` pick it up.
    pub async fn set_mode(&self, game: &str, mode: Option<&str>, pcs: &[&Pc]) {
        let res = self
            .admin(
                reqwest::Method::PUT,
                &format!("/api/games/{}/mode", urlencode(game)),
            )
            .json(&serde_json::json!({ "mode": mode }))
            .send()
            .await
            .unwrap();
        assert!(res.status().is_success(), "{}", res.text().await.unwrap());
        for pc in pcs {
            pc.agent.refresh_settings().await;
        }
    }

    pub async fn game(&self, game: &str) -> serde_json::Value {
        self.admin(reqwest::Method::GET, &format!("/api/games/{}", urlencode(game)))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    /// The files of a version as the web UI gets them; none for a version that is gone.
    pub async fn files(&self, version: &str) -> Vec<FileEntry> {
        let res = self
            .admin(reqwest::Method::GET, &format!("/api/versions/{version}/files"))
            .send()
            .await
            .unwrap();
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Vec::new();
        }
        res.error_for_status().unwrap().json().await.unwrap()
    }

    pub async fn version_count(&self, game: &str) -> i64 {
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM versions WHERE game = ?")
            .bind(game)
            .fetch_one(&self.state.db)
            .await
            .unwrap();
        n
    }
}

pub fn urlencode(s: &str) -> String {
    s.replace('%', "%25").replace(' ', "%20").replace('\'', "%27")
}

/// A Wine prefix with the given profile folders (`"tristan->steamuser"` makes a link, as
/// Proton and Laufzeit do).
pub fn make_prefix(dir: &Path, users: &[&str]) {
    std::fs::create_dir_all(dir.join("drive_c/users")).unwrap();
    std::fs::write(dir.join("system.reg"), "WINE REGISTRY Version 2\n").unwrap();
    for u in users {
        match u.split_once("->") {
            Some((link, target)) => {
                std::fs::create_dir_all(dir.join("drive_c/users").join(target)).unwrap();
                #[cfg(unix)]
                std::os::unix::fs::symlink(target, dir.join("drive_c/users").join(link)).unwrap();
                #[cfg(windows)]
                unreachable!("{link}: a prefix is on Linux");
            }
            None => std::fs::create_dir_all(dir.join("drive_c/users").join(u)).unwrap(),
        }
    }
}

/// Marks `dir` as a Syncthing folder with the given `.stignore`.
pub fn syncthing_folder(dir: &Path, stignore: &str) {
    std::fs::create_dir_all(dir.join(".stfolder")).unwrap();
    std::fs::write(dir.join(".stignore"), stignore).unwrap();
}
