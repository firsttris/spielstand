//! The instructions for Claude Code (a skill) that ship with the agent, so they always match
//! the commands this agent has.

use std::path::{Path, PathBuf};

pub const SKILL: &str = include_str!("../skill/SKILL.md");

/// Where Claude Code looks for personal skills: `$CLAUDE_CONFIG_DIR/skills`, else
/// `~/.claude/skills`.
pub fn default_dir(home: &Path) -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"))
        .join("skills")
}

/// Writes the skill to `<skills>/spielstand/SKILL.md` and returns that file.
pub fn install(skills: &Path) -> anyhow::Result<PathBuf> {
    let dir = skills.join("spielstand");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("SKILL.md");
    std::fs::write(&file, SKILL)?;
    Ok(file)
}

/// Brings a skill installed in `skills` up to this agent's version, so an update never leaves
/// Claude Code with commands or values the agent no longer has. A PC without the skill gets
/// none. Returns the file when it was rewritten.
pub fn refresh(skills: &Path) -> anyhow::Result<Option<PathBuf>> {
    let file = skills.join("spielstand/SKILL.md");
    match std::fs::read(&file) {
        Ok(bytes) if bytes == SKILL.as_bytes() => Ok(None),
        Ok(_) => install(skills).map(Some),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_skill_follows_the_agent_and_none_is_installed_unasked() {
        let tmp = tempfile::tempdir().unwrap();
        let skills = tmp.path().join("skills");
        assert_eq!(refresh(&skills).unwrap(), None);
        assert!(!skills.exists(), "no skill without `skill install`");

        let file = install(&skills).unwrap();
        assert_eq!(refresh(&skills).unwrap(), None, "already this version");

        std::fs::write(&file, "an older skill: source `prefixr`").unwrap();
        assert_eq!(refresh(&skills).unwrap(), Some(file.clone()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SKILL);
    }

    #[test]
    fn an_installed_skill_that_is_not_utf8_is_replaced_too() {
        let tmp = tempfile::tempdir().unwrap();
        let skills = tmp.path().join("skills");
        let file = install(&skills).unwrap();
        std::fs::write(&file, b"an older skill saved as Latin-1: Spielst\xe4nde").unwrap();
        assert_eq!(refresh(&skills).unwrap(), Some(file.clone()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), SKILL);
    }
}
