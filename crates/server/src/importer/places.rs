//! Which name a version gives each file of a backup, by its original path. The rules are the
//! agent's (`agent/src/disk.rs`), so a save has the same name whoever stored it. Two originals can
//! come to one name; a version holds one file of it.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use spielstand_core::{
    pack::{self, Source},
    portable,
};

/// A file of the backup: its original path with `/`, and where its bytes are now.
pub struct Original {
    pub path: String,
    pub bytes: PathBuf,
}

pub struct Placed {
    pub sources: Vec<Source>,
    /// The game's Wine prefix, if saves are in one.
    pub prefix: Option<String>,
    /// The originals another one took the name of, with that one.
    pub left_out: Vec<String>,
}

/// `/home/<user>/…` and `/var/home/<user>/…` (Bazzite, Silverblue) become `<home>/…`.
pub fn portable_original(original: &str) -> String {
    portable::linux_home_to_portable(&original.replace('\\', "/"))
}

/// The prefix a path lies in, and the path inside.
fn in_prefix(path: &str) -> Option<(String, &str)> {
    let (prefix, rest) = portable::split_at_drive_c(path)?;
    Some((portable::linux_home_to_portable(prefix), rest))
}

/// The prefix most files lie in.
fn main_prefix<'a>(paths: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (prefix, _) in paths.filter_map(in_prefix) {
        *counts.entry(prefix).or_default() += 1;
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(p, _)| p)
}

/// A save inside the game's prefix becomes `<prefix>/drive_c/…`; any other, also one in another
/// prefix, is [`portable_original`].
fn name(path: &str, prefix: Option<&str>) -> String {
    match in_prefix(path) {
        Some((own, rest)) if Some(own.as_str()) == prefix => {
            format!("{}/{}", portable::PREFIX, portable::normalize_profile(rest))
        }
        _ => portable_original(path),
    }
}

fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
    Ok(pack::sha256_file(a)? == pack::sha256_file(b)?)
}

/// The one of `files`, all of one name, that a version holds, and those that differ from it. A load
/// writes to the profile `steamuser` where there is one (`portable::resolve_in_prefix`); without it
/// nothing tells which one is meant.
fn choose(files: Vec<Original>) -> anyhow::Result<(Original, Vec<Original>)> {
    let main = |f: &Original| f.path.contains("/drive_c/users/steamuser/");
    let (mut first, mut others): (Vec<_>, Vec<_>) = files.into_iter().partition(main);
    let decided = first.len() == 1;
    first.append(&mut others);
    let mut files = first.into_iter();
    let chosen = files
        .next()
        .ok_or_else(|| anyhow::anyhow!("a name without a file"))?;
    let mut differ = vec![];
    for file in files {
        if !same_bytes(&chosen.bytes, &file.bytes)? {
            differ.push(file);
        }
    }
    if let (false, Some(other)) = (decided, differ.first()) {
        anyhow::bail!(
            "{} and {} are the same save on another PC, but differ; nothing tells which one is meant",
            chosen.path,
            other.path
        );
    }
    Ok((chosen, differ))
}

/// Names every file, each name once; an error if two different files want the same one.
pub fn place(files: Vec<Original>) -> anyhow::Result<Placed> {
    let prefix = main_prefix(files.iter().map(|f| f.path.as_str()));
    let mut by_name: BTreeMap<String, Vec<Original>> = BTreeMap::new();
    for file in files {
        by_name
            .entry(name(&file.path, prefix.as_deref()))
            .or_default()
            .push(file);
    }
    let (mut sources, mut left_out) = (vec![], vec![]);
    for (portable, files) in by_name {
        let (chosen, differ) = choose(files)?;
        left_out.extend(differ.into_iter().map(|other| {
            format!(
                "{} was left out: a load writes to the profile of {}",
                other.path, chosen.path
            )
        }));
        sources.push(Source {
            portable,
            path: chosen.bytes,
        });
    }
    Ok(Placed {
        sources,
        prefix,
        left_out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_paths_become_portable() {
        assert_eq!(
            portable_original("/home/tris/.config/G/s.dat"),
            "<home>/.config/G/s.dat"
        );
        assert_eq!(
            portable_original("/var/home/tris/.local/share/x"),
            "<home>/.local/share/x"
        );
        assert_eq!(
            portable_original("C:/Users/t/Documents/x"),
            "C:/Users/t/Documents/x"
        );
    }

    #[test]
    fn saves_in_a_prefix_get_the_prefix_form_with_a_hint() {
        let save = "/home/tris/Games/Hades/prefix/drive_c/users/steamuser/AppData/x.sav";
        let prefix = main_prefix([save].into_iter());
        assert_eq!(prefix.as_deref(), Some("<home>/Games/Hades/prefix"));
        assert_eq!(
            name(save, prefix.as_deref()),
            "<prefix>/drive_c/users/<user>/AppData/x.sav"
        );
        let elsewhere = "/home/tris/.config/G/s.dat";
        assert_eq!(main_prefix([elsewhere].into_iter()), None);
        assert_eq!(name(elsewhere, None), "<home>/.config/G/s.dat");
    }
}
