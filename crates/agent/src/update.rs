//! Updating the agent when the web UI asks: the release's binary for the server's version replaces
//! this one, but only if the project signed it and it runs, and the service carries on as the new
//! version.

use std::path::{Path, PathBuf};

pub use signature::Keys;

use crate::client::Client;

mod signature;

/// The running binary. After an earlier update replaced the file, Linux reports the path with
/// " (deleted)" appended; the file there now is the one to replace.
pub fn current_exe() -> anyhow::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(path) => PathBuf::from(path),
        None => exe,
    })
}

/// The agent of the server's version, if one of `keys` signed it; nothing of it ran before that.
pub async fn fetch(client: &Client, keys: &Keys) -> anyhow::Result<Vec<u8>> {
    let binary = client.release("").await?;
    let signature = client.release(".sig").await?;
    keys.check(&binary, &signature)?;
    Ok(binary)
}

/// `spielstand-agent.new`; Windows runs only what ends in `.exe`.
fn beside(exe: &Path, what: &str) -> PathBuf {
    exe.with_extension(format!("{what}{}", std::env::consts::EXE_SUFFIX))
}

/// Puts `new` in place of `exe`. Windows does not replace a program that runs, but renames it; the
/// old one goes with the next update, or a later one while a game still runs through it.
fn swap_in(new: &Path, exe: &Path) -> std::io::Result<()> {
    if cfg!(unix) {
        return std::fs::rename(new, exe);
    }
    let free = |old: &PathBuf| std::fs::remove_file(old).is_ok() || !old.exists();
    let old = (0..)
        .map(|n| beside(exe, &format!("old{n}")))
        .find(free)
        .expect("one is free");
    std::fs::rename(exe, &old)?;
    std::fs::rename(new, exe).inspect_err(|_| {
        let _ = std::fs::rename(&old, exe);
    })
}

/// Puts `binary` in place of `exe` if it runs and is the agent; a broken download changes nothing.
pub async fn replace(exe: &Path, binary: &[u8]) -> anyhow::Result<String> {
    let new = beside(exe, "new");
    tokio::fs::write(&new, binary).await?;
    let checked = check(&new).await;
    if checked.is_err() {
        let _ = tokio::fs::remove_file(&new).await;
    }
    let version = checked?;
    swap_in(&new, exe)?;
    Ok(version)
}

fn is_older(version: &str, than: &str) -> bool {
    let parts = |v: &str| {
        v.split('.')
            .map(|p| p.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()
    };
    matches!((parts(version), parts(than)), (Some(a), Some(b)) if a < b)
}

async fn check(new: &Path) -> anyhow::Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755)).await?;
    }
    let out = run_version(new).await?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    match text.strip_prefix("spielstand-agent ") {
        // Signed as well, but with mistakes that were mended since.
        Some(version) if is_older(version, env!("CARGO_PKG_VERSION")) => {
            anyhow::bail!("the downloaded agent is older: {version}")
        }
        Some(version) if out.status.success() => Ok(version.to_string()),
        _ => anyhow::bail!("the downloaded file is not the agent: {text}"),
    }
}

/// A file just written can be briefly "busy" for exec while another thread forks (ETXTBSY).
async fn run_version(new: &Path) -> std::io::Result<std::process::Output> {
    const ETXTBSY: i32 = 26;
    let mut tries = 0;
    loop {
        match tokio::process::Command::new(new).arg("--version").output().await {
            Err(e) if e.raw_os_error() == Some(ETXTBSY) && tries < 20 => {
                tries += 1;
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            result => return result,
        }
    }
}

/// Runs `exe` in place of this process with the same arguments; returns only if that failed.
/// Windows cannot replace a process: a new one starts, without a window, and this one ends.
pub fn restart(exe: &Path) -> anyhow::Error {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .exec()
            .into()
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        let started = std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        match started {
            Ok(_) => std::process::exit(0),
            Err(e) => e.into(),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        path
    }

    #[tokio::test]
    async fn a_binary_that_runs_as_the_agent_replaces_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let exe = script(dir.path(), "spielstand-agent", "echo old");
        let new = b"#!/bin/sh\necho 'spielstand-agent 9.9.9'\n";
        assert_eq!(replace(&exe, new).await.unwrap(), "9.9.9");
        assert_eq!(std::fs::read(&exe).unwrap(), new);
        assert!(!exe.with_extension("new").exists());
    }

    #[tokio::test]
    async fn anything_else_leaves_the_old_binary_alone() {
        let dir = tempfile::tempdir().unwrap();
        let exe = script(dir.path(), "spielstand-agent", "echo old");
        for broken in [
            &b"<html>not found</html>"[..],
            b"#!/bin/sh\necho 'spielstand-agent 9.9.9'\nexit 1\n",
            b"#!/bin/sh\necho 'spielstand-agent 0.0.1'\n",
        ] {
            assert!(replace(&exe, broken).await.is_err());
            assert_eq!(std::fs::read_to_string(&exe).unwrap(), "#!/bin/sh\necho old\n");
            assert!(!exe.with_extension("new").exists());
        }
    }
}
