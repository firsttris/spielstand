//! The agent's command line as the real binary, paired with a test server.

use std::path::PathBuf;

use serde_json::Value;
use spielstand_agent::{
    client::Client,
    config::{AgentConfig, Dirs},
};
use spielstand_protocol::PairRequest;

pub const MANIFEST: &str = "Hades:\n  files:\n    <home>/.local/share/Hades:\n      tags: [save]\n\
                            Celeste:\n  files:\n    <home>/.local/share/Celeste:\n      tags: [save]\n";

pub struct Cli {
    pub root: PathBuf,
    pub home: PathBuf,
}

pub struct Ran {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.stdout).unwrap_or_else(|e| panic!("{e}: {}", self.stdout))
    }
}

impl Cli {
    pub async fn paired(server: &super::Server) -> Self {
        Self::named(server, "desktop", MANIFEST).await
    }

    /// A PC of its own with this name, whose agent knows the games of `manifest`.
    pub async fn named(server: &super::Server, name: &str, manifest: &str) -> Self {
        let root = server.dir.path().join(format!("cli-{name}"));
        let home = root.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(root.join("manifest.yaml"), manifest).unwrap();
        let code: Value = server
            .admin(reqwest::Method::POST, "/api/pair-codes")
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
        AgentConfig {
            server: server.url.clone(),
            device_id: paired.device_id,
            token: paired.token,
            name: name.into(),
            restore_steam_cloud_games: false,
            question_seconds: 1,
        }
        .save(&Dirs::under(&root.join("agent")))
        .unwrap();
        Self { root, home }
    }

    pub fn dirs(&self) -> Dirs {
        Dirs::under(&self.root.join("agent"))
    }

    pub fn read(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.home.join(rel)).ok()
    }

    pub fn save(&self, rel: &str, content: &str) {
        let file = self.home.join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    }

    pub fn command(&self, args: &[&str]) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_spielstand-agent"));
        command
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_DATA_HOME", self.home.join(".local/share"))
            .env("SPIELSTAND_AGENT_HOME", self.root.join("agent"))
            .env("SPIELSTAND_MANIFEST", self.root.join("manifest.yaml"))
            .env("SPIELSTAND_LANG", "de")
            .env("RUST_LOG", "error");
        command
    }

    pub async fn run(&self, args: &[&str]) -> Ran {
        let out = self.command(args).output().await.unwrap();
        Ran {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into(),
            stderr: String::from_utf8_lossy(&out.stderr).into(),
        }
    }
}

pub fn game<'a>(games: &'a Value, name: &str) -> &'a Value {
    games["games"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["game"] == name)
        .unwrap_or_else(|| panic!("{name} missing: {games}"))
}
