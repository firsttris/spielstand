//! Where the agent keeps its settings (`~/.config/spielstand`) and data (`~/.local/share/spielstand`).

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug)]
pub struct Dirs {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl Dirs {
    /// `SPIELSTAND_AGENT_HOME` puts everything below one folder (tests, portable installs).
    pub fn from_env() -> Self {
        if let Ok(home) = std::env::var("SPIELSTAND_AGENT_HOME") {
            let home = PathBuf::from(home);
            return Self {
                config: home.join("config"),
                data: home.join("data"),
            };
        }
        let config = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from(".config"))
            .join("spielstand");
        // The same as `data_dir` on Linux; on Windows the one that does not roam between PCs.
        let data = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from(".local/share"))
            .join("spielstand");
        Self { config, data }
    }

    pub fn under(root: &Path) -> Self {
        Self {
            config: root.join("config"),
            data: root.join("data"),
        }
    }

    pub fn config_file(&self) -> PathBuf {
        self.config.join("agent.toml")
    }
    pub fn db(&self) -> PathBuf {
        self.data.join("agent.db")
    }
    pub fn outbox(&self) -> PathBuf {
        self.data.join("outbox")
    }
    /// Packages the server refused as invalid.
    pub fn rejected(&self) -> PathBuf {
        self.outbox().join("rejected")
    }
    pub fn cache(&self) -> PathBuf {
        self.data.join("cache")
    }
    /// What the packages in the cache hold, a file for each (see `kept`).
    pub fn cached_versions(&self) -> PathBuf {
        self.data.join("cached-versions")
    }
    pub fn trash(&self) -> PathBuf {
        self.data.join("trash")
    }
    pub fn running(&self) -> PathBuf {
        self.data.join("running")
    }
    /// The files the agent's processes lock against each other (see `locks`).
    pub fn locks(&self) -> PathBuf {
        self.data.join("locks")
    }
    /// What each load is about to change, until it is over (see `journal`).
    pub fn loads(&self) -> PathBuf {
        self.data.join("loads")
    }
    /// Its time is when the agent last looked through the whole manifest.
    pub fn last_full_scan(&self) -> PathBuf {
        self.data.join("last-full-scan")
    }
    /// Its time is when the agent last removed old files (see `expiry`).
    pub fn last_tidied(&self) -> PathBuf {
        self.data.join("last-tidied")
    }
    pub fn ludusavi(&self) -> PathBuf {
        self.data.join("ludusavi")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct AgentConfig {
    pub server: String,
    pub device_id: String,
    pub token: String,
    pub name: String,
    /// Games whose saves Steam Cloud syncs are only backed up, unless this is on.
    #[serde(default)]
    pub restore_steam_cloud_games: bool,
    /// How long a conflict question waits for an answer before the local state is kept.
    #[serde(default = "default_question_seconds")]
    pub question_seconds: u64,
}

fn default_question_seconds() -> u64 {
    60
}

impl AgentConfig {
    pub fn load(dirs: &Dirs) -> anyhow::Result<Self> {
        let path = dirs.config_file();
        let text = std::fs::read_to_string(&path)
            .map_err(|e| anyhow::anyhow!("{}: {e} (run `spielstand-agent pair` first)", path.display()))?;
        Ok(toml::from_str(&text)?)
    }

    pub fn save(&self, dirs: &Dirs) -> anyhow::Result<()> {
        std::fs::create_dir_all(&dirs.config)?;
        // The token is never readable for others, not even for a moment, and a crash leaves the old
        // file or the new one: without it the PC is no longer paired.
        // On Windows the profile's folders are the person's own already.
        let mut new = tempfile::Builder::new();
        new.prefix(".agent.toml.");
        #[cfg(unix)]
        new.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600));
        let mut new = new.tempfile_in(&dirs.config)?;
        new.write_all(toml::to_string_pretty(self)?.as_bytes())?;
        new.as_file().sync_all()?;
        new.persist(dirs.config_file())?;
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn config(token: &str) -> AgentConfig {
        AgentConfig {
            server: "http://homeserver:8467".into(),
            device_id: "d".into(),
            token: token.into(),
            name: "deck".into(),
            restore_steam_cloud_games: false,
            question_seconds: 60,
        }
    }

    #[test]
    fn the_token_is_replaced_as_a_whole_and_never_in_a_file_others_can_read() {
        let root = tempfile::tempdir().unwrap();
        let dirs = Dirs::under(root.path());
        let file = dirs.config_file();
        std::fs::create_dir_all(&dirs.config).unwrap();
        std::fs::write(&file, "from an older agent").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        // Whoever has the old file open does not get to see the new token.
        let mut opened = std::fs::File::open(&file).unwrap();
        config("secret").save(&dirs).unwrap();
        let mut seen = String::new();
        std::io::Read::read_to_string(&mut opened, &mut seen).unwrap();
        assert_eq!(seen, "from an older agent");
        assert_eq!(AgentConfig::load(&dirs).unwrap().token, "secret");
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            std::fs::read_dir(&dirs.config).unwrap().count(),
            1,
            "nothing left over"
        );
    }
}
