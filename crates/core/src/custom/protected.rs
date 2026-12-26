//! The places below the home folder no version has a file in.

/// Where keys and passwords are, below the home folder, and the places programs are started from by
/// themselves: what is written there runs. A path that could reach one of them, or a
/// folder that holds one (backed up as a whole), is refused; the agent also never backs up a
/// file there, whatever named it.
pub(super) const PROTECTED_PLACES: &[&[&str]] = &[
    &[".ssh"],
    &[".gnupg"],
    &[".password-store"],
    &[".pki"],
    &[".aws"],
    &[".kube"],
    &[".local", "share", "keyrings"],
    &[".local", "share", "spielstand"],
    &[".config", "spielstand"],
    // The shells' files, the desktop's and systemd's (bash(1), zsh(1), the Autostart and Base
    // Directory specifications, systemd.unit(5), environment.d(5), pam_env(8)).
    &[".bashrc"],
    &[".bash_profile"],
    &[".bash_login"],
    &[".bash_logout"],
    &[".bash_aliases"],
    &[".profile"],
    &[".zshrc"],
    &[".zshenv"],
    &[".zprofile"],
    &[".zlogin"],
    &[".zlogout"],
    &[".xprofile"],
    &[".xinitrc"],
    &[".xsession"],
    &[".xsessionrc"],
    &[".pam_environment"],
    &[".config", "autostart"],
    &[".config", "autostart-scripts"],
    &[".config", "plasma-workspace"],
    &[".config", "systemd"],
    &[".config", "environment.d"],
    &[".config", "fish"],
    &[".local", "bin"],
    &[".local", "share", "systemd"],
    &[".local", "share", "applications"],
    &[".local", "share", "dbus-1"],
    // On Windows: Spielstand's token, and saved passwords, keys and the programs started with it.
    &["appdata", "roaming", "spielstand"],
    &["appdata", "local", "spielstand"],
    &["appdata", "roaming", "microsoft"],
    &["appdata", "local", "microsoft", "credentials"],
    &["appdata", "local", "microsoft", "vault"],
];

/// A file inside one of the protected folders of `home`: never backed up.
pub fn is_protected_file(file: &std::path::Path, home: &std::path::Path) -> bool {
    let Ok(rest) = file.strip_prefix(home) else {
        return false;
    };
    let names: Vec<String> = rest
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    PROTECTED_PLACES
        .iter()
        .any(|place| names.len() >= place.len() && names.iter().zip(place.iter()).all(|(n, p)| n == p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_starts_by_itself_is_protected() {
        let home = std::path::Path::new("/home/t");
        let at = |p: &str| is_protected_file(&home.join(p), home);
        for path in [
            ".bashrc",
            ".zshenv",
            ".profile",
            ".config/autostart/game.desktop",
            ".config/systemd/user/game.service",
            ".config/environment.d/10.conf",
            ".config/fish/config.fish",
            ".local/bin/ls",
            ".local/share/systemd/user/game.service",
        ] {
            assert!(at(path), "{path}");
        }
        for path in [
            ".bashrc-game/save",
            ".config/fishing/save",
            ".local/share/binary/save",
        ] {
            assert!(!at(path), "{path}");
        }
    }

    #[test]
    fn files_in_protected_folders_are_recognised() {
        let home = std::path::Path::new("/home/t");
        let at = |p: &str| is_protected_file(&home.join(p), home);
        assert!(at(".ssh/id_ed25519"));
        assert!(at(".local/share/keyrings/login.keyring"));
        assert!(at(".config/Spielstand/agent.toml"));
        assert!(!at(".local/share/Indie/keyrings.sav"));
        assert!(!at(".local/share/Indie/.ssh"));
        assert!(!is_protected_file(std::path::Path::new("/srv/.ssh/x"), home));
    }
}
