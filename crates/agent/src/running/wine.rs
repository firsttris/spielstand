//! A game that Wine shows by its place on the prefix's drive (`C:\Games\Hades\Hades.exe`): where that
//! is on the disk. Which prefix it runs in is in the process's environment, as Ludusavi reads it
//! (`linux_wine_drive_c_dir`, `src/watch.rs`).

use std::path::{Path, PathBuf};

use crate::disk::real_path;

const DRIVE: &str = "c:/";

/// What Wine itself runs in every prefix (`services.exe`, `explorer.exe`), as long as anything runs there.
const WINDOWS: &str = "c:/windows/";

/// `text`, normalized, names a program on a prefix's drive.
fn is_on_the_drive(text: &str) -> bool {
    text.contains(DRIVE) && !text.contains(WINDOWS)
}

/// The prefix a process with this environment (`/proc/<pid>/environ`) runs in.
fn prefix_of(environ: &str) -> Option<PathBuf> {
    let value = |name: &str| {
        environ
            .split('\0')
            .filter_map(|entry| entry.split_once('='))
            .find(|(key, path)| *key == name && path.starts_with('/'))
            .map(|(_, path)| PathBuf::from(path))
    };
    value("WINEPREFIX")
        .or_else(|| Some(value("STEAM_COMPAT_DATA_PATH")?.join("pfx")))
        .or_else(|| Some(value("HOME")?.join(".wine")))
}

/// `texts` with the drive replaced by its folder in `prefix`: as the environment names it, and by its
/// real path. umu names the prefix by a link in it that leads back to it (`<prefix>/pfx`,
/// `setup_pfx` in `umu/umu_run.py`).
fn on_the_disk(texts: &[String], prefix: &Path) -> Vec<String> {
    let mut drives: Vec<String> = [prefix.to_path_buf(), real_path(prefix)]
        .iter()
        .map(|p| format!("{}/", p.join("drive_c").to_string_lossy().to_lowercase()))
        .collect();
    drives.dedup();
    let on_the_drive = texts.iter().filter(|t| is_on_the_drive(t));
    on_the_drive
        .flat_map(|text| drives.iter().map(move |drive| text.replace(DRIVE, drive)))
        .collect()
}

/// Where the programs that `texts` name on a prefix's drive are on the disk. The environment is read
/// only for a process that names one; on Windows `C:` is the drive itself.
pub(super) fn places(texts: &[String], pid: u32) -> Vec<String> {
    if cfg!(windows) || !texts.iter().any(|t| is_on_the_drive(t)) {
        return vec![];
    }
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    prefix_of(&String::from_utf8_lossy(&environ))
        .map(|prefix| on_the_disk(texts, &prefix))
        .unwrap_or_default()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_environment_names_the_prefix() {
        let prefix = |environ: &str| prefix_of(environ).map(|p| p.to_string_lossy().to_string());
        let all = "HOME=/home/deck\0STEAM_COMPAT_DATA_PATH=/s/compatdata/1\0WINEPREFIX=/games/pfx/\0";
        assert_eq!(prefix(all).as_deref(), Some("/games/pfx/"));
        let steam = "HOME=/home/deck\0WINEPREFIX=\0STEAM_COMPAT_DATA_PATH=/s/compatdata/1";
        assert_eq!(prefix(steam).as_deref(), Some("/s/compatdata/1/pfx"));
        assert_eq!(prefix("HOME=/home/deck").as_deref(), Some("/home/deck/.wine"));
        assert_eq!(prefix("LANG=de_DE"), None);
    }

    #[test]
    fn a_program_on_the_drive_is_found_in_the_prefix_and_wines_own_are_not() {
        let texts = [
            "\"c:/games/hades/hades.exe\" -dx11".to_string(),
            "c:/windows/system32/services.exe".to_string(),
            "/usr/bin/wine".to_string(),
        ];
        assert_eq!(
            on_the_disk(&texts, Path::new("/G/Pfx/")),
            ["\"/g/pfx/drive_c/games/hades/hades.exe\" -dx11"]
        );
    }

    #[test]
    fn a_prefix_named_by_its_link_to_itself_is_found_by_its_real_path() {
        let tmp = tempfile::tempdir().unwrap();
        let prefix = tmp.path().join("hades");
        std::fs::create_dir_all(&prefix).unwrap();
        std::os::unix::fs::symlink(&prefix, prefix.join("pfx")).unwrap();
        let found = on_the_disk(&["c:/hades/hades.exe".into()], &prefix.join("pfx"));
        let real = real_path(&prefix).join("drive_c/hades/hades.exe");
        assert!(
            found.contains(&real.to_string_lossy().to_lowercase()),
            "{found:?}"
        );
    }
}
