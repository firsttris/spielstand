//! What the agents and the web UI send, against the demo server.

use chrono::{DateTime, Utc};
use futures::SinkExt;
use spielstand_core::pack::{self, Source};
use spielstand_protocol::{BaseReport, PairRequest, PairResponse, PresenceReport, VersionMeta, paths};
use spielstand_server::framing;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

use crate::{ZELDA, versions};

pub struct Demo {
    pub url: String,
    pub http: reqwest::Client,
    pub cookie: String,
    pub dir: std::path::PathBuf,
}

pub struct Device {
    pub id: String,
    pub token: String,
    pub agent_version: String,
}

impl Demo {
    pub async fn pair(&self, name: &str, os: &str, agent_version: &str) -> anyhow::Result<Device> {
        let code: serde_json::Value = self
            .http
            .post(format!("{}/api/pair-codes", self.url))
            .header("cookie", &self.cookie)
            .header("x-spielstand-csrf", "1")
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let req = PairRequest {
            code: code["code"].as_str().unwrap_or_default().to_string(),
            name: name.into(),
            hostname: name.to_lowercase().replace(' ', "-"),
            os: os.into(),
            agent_version: agent_version.into(),
            previous: None,
        };
        let res: PairResponse = self
            .http
            .post(format!("{}{}", self.url, paths::PAIR))
            .json(&req)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(Device {
            id: res.device_id,
            token: res.token,
            agent_version: agent_version.into(),
        })
    }

    pub async fn upload(
        &self,
        device: &Device,
        game: &str,
        content: &str,
        parent: Option<&str>,
        at: DateTime<Utc>,
        minutes: u64,
    ) -> anyhow::Result<String> {
        self.upload_files(
            device,
            game,
            versions::save_and_settings(game, content),
            parent,
            at,
            minutes,
        )
        .await
    }

    /// A version with these files (portable path, content).
    pub async fn upload_files(
        &self,
        device: &Device,
        game: &str,
        files: Vec<(String, String)>,
        parent: Option<&str>,
        at: DateTime<Utc>,
        minutes: u64,
    ) -> anyhow::Result<String> {
        let (meta, blob) = versions::version(&self.dir, game, &files, parent, at, minutes)?;
        self.send(device, meta, blob).await
    }

    /// A Switch game's version: keyed by title id, named by the emulator, files in `<switch>/`.
    pub async fn upload_switch(
        &self,
        device: &Device,
        title: &str,
        content: &str,
        at: DateTime<Utc>,
        minutes: u64,
    ) -> anyhow::Result<String> {
        let (mut meta, _) = versions::version(
            &self.dir,
            ZELDA,
            &versions::save_and_settings(ZELDA, content),
            None,
            at,
            minutes,
        )?;
        let save = self.dir.join(format!("{}.switch", meta.id));
        std::fs::write(&save, content.repeat(512))?;
        let blob = self.dir.join(format!("{}.switch.tar.zst", meta.id));
        let packed = pack::pack(
            &[Source {
                portable: "<switch>/slot_0/progress.sav".into(),
                path: save,
            }],
            &blob,
        )?;
        meta.content_hash = packed.content_hash;
        meta.blob_sha256 = packed.blob_sha256;
        meta.blob_size = packed.blob_size;
        meta.files = packed.files;
        meta.title = Some(title.into());
        self.send(device, meta, blob).await
    }

    pub async fn send(
        &self,
        device: &Device,
        meta: VersionMeta,
        blob: std::path::PathBuf,
    ) -> anyhow::Result<String> {
        let mut body = framing::encode_prefix(&serde_json::to_vec(&meta)?);
        body.extend(std::fs::read(blob)?);
        self.http
            .post(format!("{}{}", self.url, paths::VERSIONS))
            .bearer_auth(&device.token)
            .body(body)
            .send()
            .await?
            .error_for_status()?;
        Ok(meta.id)
    }

    pub async fn agent_post(
        &self,
        device: &Device,
        path: &str,
        body: serde_json::Value,
    ) -> anyhow::Result<()> {
        self.http
            .post(format!("{}{path}", self.url))
            .bearer_auth(&device.token)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn admin_put(&self, path: &str, body: serde_json::Value) -> anyhow::Result<()> {
        self.http
            .put(format!("{}{path}", self.url))
            .header("cookie", &self.cookie)
            .header("x-spielstand-csrf", "1")
            .json(&body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn base(&self, device: &Device, game: &str, version: &str) -> anyhow::Result<()> {
        let report = BaseReport {
            game: game.into(),
            version: version.into(),
        };
        self.http
            .post(format!("{}{}", self.url, paths::BASES))
            .bearer_auth(&device.token)
            .json(&report)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn presence(&self, device: &Device, game: Option<&str>) -> anyhow::Result<()> {
        self.http
            .post(format!("{}{}", self.url, paths::PRESENCE))
            .bearer_auth(&device.token)
            .json(&PresenceReport {
                game: game.map(str::to_string),
            })
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    /// An open WebSocket makes the device show up as online.
    pub async fn connect(&self, device: &Device) -> anyhow::Result<impl Sized + use<>> {
        let mut req = format!("{}{}", self.url.replacen("http", "ws", 1), paths::WS).into_client_request()?;
        req.headers_mut()
            .insert("authorization", format!("Bearer {}", device.token).parse()?);
        let (mut ws, _) = tokio_tungstenite::connect_async(req).await?;
        let hello = serde_json::json!({ "type": "hello", "agentVersion": device.agent_version });
        ws.send(Message::Text(hello.to_string().into())).await?;
        Ok(ws)
    }
}
