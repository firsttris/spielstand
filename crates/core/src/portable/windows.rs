//! A Windows PC as the inside of one Wine prefix: its system drive is `<prefix>/drive_c`, the
//! person's folder `drive_c/users/<user>`. A Windows game's save so has the same path, and the
//! same content hash, whether the game runs on Windows, under Proton or in a prefix of its own.

use std::path::{Path, PathBuf};

use super::{Anchors, PREFIX, WINE_USER, is_in_prefix, join, rel};

/// The folders of the system drive outside the person's own that games save in, as Wine spells
/// them (`dlls/shell32/shellpath.c`: `CSIDL_COMMON_APPDATA`, `CSIDL_PUBLIC`).
const SHARED: [&str; 2] = ["ProgramData", "users/Public"];

fn profile() -> String {
    format!("{PREFIX}/drive_c/users/{WINE_USER}")
}

/// The path of a file outside the launchers' roots; `None` for one in another person's folder or
/// on another drive, which means nothing on another PC.
pub fn to_portable(path: &Path, home: &Path, drive: &Path) -> Option<String> {
    if let Some(rest) = rel(path, home) {
        return Some(join(&profile(), &rest));
    }
    let rest = rel(path, drive)?;
    let lower = rest.to_lowercase();
    let shared = SHARED.iter().find_map(|folder| {
        let below = lower.strip_prefix(&folder.to_lowercase())?;
        (below.is_empty() || below.starts_with('/')).then(|| format!("{folder}{}", &rest[folder.len()..]))
    });
    match shared {
        Some(rest) => Some(join(&format!("{PREFIX}/drive_c"), &rest)),
        None if lower.starts_with("users/") => None,
        None => Some(join(&format!("{PREFIX}/drive_c"), &rest)),
    }
}

/// Whether every name in a portable path means a file of that name on Windows. A colon would open
/// a second stream of another file, `CON` a device, and a dot at the end is dropped, so two names
/// become one (Microsoft, "Naming Files, Paths, and Namespaces").
pub fn has_names_here(portable: &str) -> bool {
    let below = match portable.starts_with('<') {
        true => portable.split_once('>').map_or("", |(_, rest)| rest),
        // A drive's own path (`D:/Games/…`)
        false => portable.get(2..).unwrap_or(""),
    };
    below
        .split('/')
        .filter(|name| !name.is_empty() && *name != WINE_USER)
        .all(is_name)
}

fn is_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |device: &str| {
        let number = stem.strip_prefix(device);
        number.is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
    };
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT");
    let odd = |c: char| c.is_control() || r#"<>:"|?*\"#.contains(c);
    !device && !name.contains(odd) && !name.ends_with(['.', ' '])
}

/// Where a `<prefix>/…` path is on this PC; `None` for a prefix's own files (`system.reg`).
pub fn place(portable: &str, home: &Path, drive: &Path) -> Option<PathBuf> {
    if let Some(rest) = portable.strip_prefix(&profile()) {
        let below = rest.is_empty() || rest.starts_with('/');
        return below.then(|| home.join(rest.trim_start_matches('/')));
    }
    let rest = portable.strip_prefix(PREFIX)?.strip_prefix("/drive_c/")?;
    Some(drive.join(rest))
}

/// Whether a version with this path needs a Wine prefix to go into on this device.
pub fn needs_prefix(portable: &str, anchors: &Anchors) -> bool {
    is_in_prefix(portable) && anchors.windows.is_none()
}

/// Where saves may be written besides the person's folder and the launchers' roots.
pub(super) fn is_shared_folder(path: &Path, anchors: &Anchors) -> bool {
    anchors
        .windows
        .as_ref()
        .is_some_and(|drive| SHARED.iter().any(|folder| path.starts_with(drive.join(folder))))
}

#[cfg(test)]
mod tests {
    use super::super::{Unplaced, from_portable, is_allowed_target, place, to_portable};
    use super::*;

    /// With `/`, which both systems read as a separator, so this runs on both.
    fn pc() -> Anchors {
        Anchors {
            home: "C:/Users/Tris".into(),
            roots: vec![("steam".into(), "C:/Program Files (x86)/Steam".into())],
            windows: Some("C:/".into()),
        }
    }

    #[test]
    fn a_save_on_windows_has_the_path_it_has_in_a_prefix() {
        let deck = Path::new("/home/deck/.local/share/Steam/steamapps/compatdata/1/pfx");
        for (windows, in_prefix) in [
            (
                "C:/Users/Tris/AppData/Roaming/Hades/a.sav",
                "drive_c/users/steamuser/AppData/Roaming/Hades/a.sav",
            ),
            ("C:/ProgramData/Game/a.sav", "drive_c/ProgramData/Game/a.sav"),
            (
                "C:/users/Public/Documents/a.sav",
                "drive_c/users/Public/Documents/a.sav",
            ),
            ("C:/Games/Old/a.sav", "drive_c/Games/Old/a.sav"),
        ] {
            let portable = to_portable(Path::new(windows), &pc());
            assert_eq!(
                Some(&portable),
                super::super::to_portable_in_prefix(&deck.join(in_prefix), deck).as_ref()
            );
            assert_eq!(from_portable(&portable, &pc()), Some(PathBuf::from(windows)));
        }
        let shared = to_portable(Path::new("C:/Users/public/Documents/a.sav"), &pc());
        assert_eq!(shared, "<prefix>/drive_c/users/Public/Documents/a.sav");
    }

    #[test]
    fn a_launchers_root_wins_as_on_linux() {
        let save = Path::new("C:/Program Files (x86)/Steam/userdata/1/2/remote/a.sav");
        assert_eq!(to_portable(save, &pc()), "<root:steam>/userdata/1/2/remote/a.sav");
    }

    #[test]
    fn what_belongs_to_this_pc_only_stays_as_it_is() {
        for path in ["C:/Users/Other/AppData/x", "D:/Games/x"] {
            assert_eq!(to_portable(Path::new(path), &pc()), path);
        }
    }

    #[test]
    fn a_native_linux_save_has_no_place_on_windows() {
        for portable in [
            "<home>/.config/unity3d/Game/a.sav",
            "<prefix>/system.reg",
            "<prefix>/drive_d/x",
        ] {
            assert_eq!(place(portable, &pc()), Err(Unplaced::Unknown), "{portable}");
        }
    }

    #[test]
    fn a_name_that_is_another_file_on_windows_has_no_place() {
        for name in ["a:b", "NUL", "con.sav", "com1", "slot.", "slot ", "a\\b", "what?"] {
            let portable = format!("<root:steam>/userdata/{name}");
            assert_eq!(place(&portable, &pc()), Err(Unplaced::Unknown), "{name}");
        }
        for name in ["console.sav", "com10", ".hidden", "Slot 1.sav", "Größe.sav"] {
            assert!(
                place(&format!("<prefix>/drive_c/users/<user>/{name}"), &pc()).is_ok(),
                "{name}"
            );
        }
        assert!(place("D:/Games/a.sav", &pc()).is_ok());
    }

    #[test]
    fn saves_are_written_only_where_games_keep_them() {
        let allowed = |path: &str| is_allowed_target(Path::new(path), &pc(), None);
        assert!(allowed("C:/Users/Tris/Documents/a.sav"));
        assert!(allowed("C:/ProgramData/Game/a.sav"));
        assert!(!allowed("C:/Windows/System32/a.dll"));
        assert!(!allowed("C:/Users/Other/a.sav"));
        assert!(!allowed("C:/ProgramData/../Windows/a.dll"));
    }
}
