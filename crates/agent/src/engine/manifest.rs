//! Ludusavi's manifest: the games it knows and where they keep their saves.

use std::time::SystemTime;

use ludusavi::resource::{ResourceFile, cache::Cache, config::Config, manifest::Manifest};

use super::Ludusavi;

/// When the manifest is downloaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Download {
    /// When the one here is older than a day.
    WhenOld,
    /// Only when there is none: a game that waits for its start does not wait for a download.
    WhenMissing,
}

/// A manifest file to use instead (offline, tests).
fn given() -> Option<std::ffi::OsString> {
    std::env::var_os("SPIELSTAND_MANIFEST")
}

/// On a thread of its own: Ludusavi's client blocks, which reqwest refuses on a thread of the async
/// runtime (it panics in a debug build).
fn update(config: &Config) {
    let download = || {
        let mut cache = Cache::load().unwrap_or_default();
        Manifest::update_mut(config, &mut cache, false).map_err(|e| format!("{e:?}"))
    };
    let done = std::thread::scope(|s| s.spawn(download).join());
    if let Err(e) = done.unwrap_or_else(|_| Err("the download crashed".into())) {
        tracing::warn!("manifest update: {e}");
    }
}

fn read(config: &Config) -> anyhow::Result<Manifest> {
    let manifest = Manifest::load().map_err(|e| anyhow::anyhow!("manifest: {e:?}"))?;
    Ok(manifest.with_extensions(config))
}

pub(super) fn load(config: &Config, download: Download) -> anyhow::Result<Manifest> {
    if let Some(file) = given() {
        let text = std::fs::read_to_string(&file)?;
        let manifest = Manifest::load_from_string(&text).map_err(|e| anyhow::anyhow!("manifest: {e:?}"))?;
        return Ok(manifest.with_extensions(config));
    }
    if download == Download::WhenOld || !Manifest::path().exists() {
        update(config);
    }
    read(config)
}

fn written() -> Option<SystemTime> {
    let file = Manifest::path().as_std_path_buf().ok()?;
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

impl Ludusavi {
    /// For the service, which runs for weeks: downloads the manifest when it is older than a day
    /// and goes on with the new one. Blocks for as long as that takes.
    pub(super) fn renew_manifest(&self) {
        if !self.downloads || given().is_some() {
            return;
        }
        let before = written();
        update(&self.config);
        if written() == before {
            return;
        }
        match read(&self.config) {
            Ok(manifest) => {
                tracing::info!("new manifest: {} games", manifest.0.len());
                self.use_manifest(manifest);
            }
            Err(e) => tracing::warn!("keeping the old manifest: {e:#}"),
        }
    }
}
