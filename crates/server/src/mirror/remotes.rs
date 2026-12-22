//! Where a mirror lies: a folder, or anything rclone reaches.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use tokio::process::Command;

#[async_trait]
pub trait Remote: Send + Sync {
    async fn put(&self, local: &Path, rel: &str) -> anyhow::Result<()>;
    async fn get(&self, rel: &str, local: &Path) -> anyhow::Result<()>;
    /// Every file below the folder `dir` (`""`: the whole mirror), as paths from the mirror's
    /// root. A folder that does not exist has none; one that cannot be read is an error.
    async fn list_dir(&self, dir: &str) -> anyhow::Result<Vec<String>>;
    async fn list(&self) -> anyhow::Result<Vec<String>> {
        self.list_dir("").await
    }
    async fn delete(&self, rel: &str) -> anyhow::Result<()>;
}

pub struct LocalDir(pub PathBuf);

/// Whether a folder has a name the server gives: a game's, `_` or `_state`.
fn may_hold_versions(dir: &Path) -> bool {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    name.starts_with('_') || spielstand_core::slug(&name) == name
}

#[async_trait]
impl Remote for LocalDir {
    async fn put(&self, local: &Path, rel: &str) -> anyhow::Result<()> {
        let target = self.0.join(rel);
        if let Some(p) = target.parent() {
            tokio::fs::create_dir_all(p).await?;
        }
        let tmp = target.with_extension("partial");
        tokio::fs::copy(local, &tmp).await?;
        tokio::fs::rename(&tmp, &target).await?;
        Ok(())
    }
    async fn get(&self, rel: &str, local: &Path) -> anyhow::Result<()> {
        tokio::fs::copy(self.0.join(rel), local).await?;
        Ok(())
    }
    async fn list_dir(&self, dir: &str) -> anyhow::Result<Vec<String>> {
        let (root, start) = (self.0.clone(), self.0.join(dir));
        tokio::task::spawn_blocking(move || {
            if let Err(e) = std::fs::read_dir(&start) {
                return match e.kind() {
                    ErrorKind::NotFound => Ok(vec![]),
                    _ => Err(anyhow::anyhow!("{}: {e}", start.display())),
                };
            }
            let mut out = vec![];
            let mut stack = vec![start];
            while let Some(dir) = stack.pop() {
                let entries = match std::fs::read_dir(&dir)
                    .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
                {
                    Ok(entries) => entries,
                    Err(e) if dir == root || may_hold_versions(&dir) => {
                        return Err(anyhow::anyhow!("{}: {e}", dir.display()));
                    }
                    // Not every folder below is ours to read (`lost+found` on a disk of its own).
                    Err(_) => continue,
                };
                for e in entries {
                    let p = e.path();
                    if p.is_dir() {
                        stack.push(p);
                    } else if let Ok(rel) = p.strip_prefix(&root) {
                        out.push(rel.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
            Ok(out)
        })
        .await?
    }
    async fn delete(&self, rel: &str) -> anyhow::Result<()> {
        let _ = tokio::fs::remove_file(self.0.join(rel)).await;
        Ok(())
    }
}

/// rclone's exit code for "directory not found" (<https://rclone.org/docs/#exit-code>).
const RCLONE_NO_SUCH_DIR: i32 = 3;

pub struct Rclone {
    pub bin: String,
    pub remote: String,
}

impl Rclone {
    fn target(&self, rel: &str) -> String {
        format!("{}/{}", self.remote.trim_end_matches('/'), rel)
    }

    async fn output(&self, args: &[&str]) -> anyhow::Result<std::process::Output> {
        Ok(Command::new(&self.bin).args(args).output().await?)
    }

    async fn run(&self, args: &[&str]) -> anyhow::Result<String> {
        Self::text(args, self.output(args).await?)
    }

    fn text(args: &[&str], out: std::process::Output) -> anyhow::Result<String> {
        anyhow::ensure!(
            out.status.success(),
            "rclone {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

#[async_trait]
impl Remote for Rclone {
    async fn put(&self, local: &Path, rel: &str) -> anyhow::Result<()> {
        let (local, target) = (local.to_string_lossy(), self.target(rel));
        let mut args = vec!["copyto", &local, &target];
        // rclone skips a file it takes for unchanged, on a remote without times and checksums
        // by its size alone; a list of current states keeps its size when one changes. A package
        // never changes, so it may be skipped.
        if rel.ends_with(".json") {
            args.push("--ignore-times");
        }
        self.run(&args).await.map(|_| ())
    }
    async fn get(&self, rel: &str, local: &Path) -> anyhow::Result<()> {
        // Not skipped either: `local` may still hold the last file fetched, of the same size.
        let (target, local) = (self.target(rel), local.to_string_lossy());
        self.run(&["copyto", &target, &local, "--ignore-times"])
            .await
            .map(|_| ())
    }
    async fn list_dir(&self, dir: &str) -> anyhow::Result<Vec<String>> {
        let (target, prefix) = match dir {
            "" => (self.remote.clone(), String::new()),
            dir => (self.target(dir), format!("{dir}/")),
        };
        let args = ["lsf", "-R", "--files-only", &target];
        let out = self.output(&args).await?;
        if out.status.code() == Some(RCLONE_NO_SUCH_DIR) {
            return Ok(vec![]);
        }
        let out = Self::text(&args, out)?;
        Ok(out.lines().map(|line| format!("{prefix}{line}")).collect())
    }
    async fn delete(&self, rel: &str) -> anyhow::Result<()> {
        self.run(&["deletefile", &self.target(rel)]).await.map(|_| ())
    }
}

pub fn remote(spec: &str, rclone: &str) -> Box<dyn Remote> {
    if spec.starts_with('/') || spec.starts_with('.') {
        Box::new(LocalDir(PathBuf::from(spec)))
    } else {
        Box::new(Rclone {
            bin: rclone.to_string(),
            remote: spec.to_string(),
        })
    }
}
