//! Which Steam app a game is: the Ludusavi manifest names every game the agents report and gives
//! most of them a Steam id (`steam: {id: …}`, ludusavi `src/resource/manifest.rs`, `SteamMetadata`).
//! Only the ids are kept, in a small JSON file in the data folder.
//!
//! The manifest (about 18 MB) is read line by line: a YAML parser holds about 300 MB for it, too
//! much for a small home server. The file is generated (ludusavi-manifest) and always has the same
//! shape: a game's name at column 0, `  steam:` and `    id: <n>` below it. A test compares the
//! result with a YAML parser on the real file.

use std::{collections::BTreeMap, io::BufRead};

/// Game name (the manifest's key, which is the game's id here) → Steam app id.
pub type SteamIds = BTreeMap<String, u32>;

/// The Steam ids of a manifest; games without one are left out.
pub fn parse(reader: impl BufRead) -> anyhow::Result<SteamIds> {
    let mut ids = SteamIds::new();
    let mut game: Option<String> = None;
    let mut in_steam = false;
    for line in reader.lines() {
        let line = line?;
        if line.is_empty() || line.starts_with('#') || line == "---" {
            continue;
        }
        if !line.starts_with(' ') {
            game = key(&line);
            in_steam = false;
        } else if !line.starts_with("   ") {
            in_steam = line == "  steam:";
        } else if in_steam
            && let (Some(g), Some(id)) = (&game, line.strip_prefix("    id: "))
            && let Ok(id) = id.trim().parse()
        {
            ids.insert(g.clone(), id);
        }
    }
    Ok(ids)
}

/// The name in a top-level line: `Hades:` or `"Name: with \"quotes\"":`.
fn key(line: &str) -> Option<String> {
    let raw = line.strip_suffix(':')?;
    if let Some(quoted) = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')) {
        return serde_json::from_str(&format!("\"{quoted}\"")).ok();
    }
    if let Some(quoted) = raw.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) {
        return Some(quoted.replace("''", "'"));
    }
    Some(raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"---
"!4RC4N01D!":
  steam:
    id: 777010
Hades:
  files:
    "<home>/Documents/Saved Games/Hades":
      tags:
        - save
  installDir:
    Hades: {}
  steam:
    id: 1145360
  id:
    steamExtra: [1, 2]
"Hades: Extra":
  steam: {}
Only GOG:
  gog:
    id: 1234
"Cat's \"Puzzle\" /\\":
  launch:
    "<base>/id: 9":
      - when:
          - store: steam
  steam:
    id: 5
"#;

    /// The same, read the slow way.
    fn with_a_yaml_parser(manifest: &[u8]) -> SteamIds {
        #[derive(serde::Deserialize)]
        struct Game {
            steam: Option<Steam>,
        }
        #[derive(serde::Deserialize)]
        struct Steam {
            id: Option<u32>,
        }
        let games: BTreeMap<String, Game> = serde_yaml::from_slice(manifest).unwrap();
        games
            .into_iter()
            .filter_map(|(name, game)| Some((name, game.steam?.id?)))
            .collect()
    }

    #[test]
    fn only_games_with_a_steam_id_are_kept() {
        let ids = parse(MANIFEST.as_bytes()).unwrap();
        assert_eq!(
            ids,
            BTreeMap::from([
                ("!4RC4N01D!".into(), 777010),
                ("Cat's \"Puzzle\" /\\".into(), 5),
                ("Hades".into(), 1145360),
            ])
        );
        assert_eq!(ids, with_a_yaml_parser(MANIFEST.as_bytes()));
    }

    /// The real manifest (about 18 MB): `SPIELSTAND_MANIFEST=… cargo test -p spielstand-server
    /// steam_ids -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_manifest_parses() {
        let path = std::env::var("SPIELSTAND_MANIFEST").expect("SPIELSTAND_MANIFEST");
        let started = std::time::Instant::now();
        let ids = parse(std::io::BufReader::new(std::fs::File::open(&path).unwrap())).unwrap();
        eprintln!("{} ids in {:?}", ids.len(), started.elapsed());
        assert_eq!(ids.get("Hades"), Some(&1145360));
        assert!(ids.len() > 10_000);
        assert_eq!(ids, with_a_yaml_parser(&std::fs::read(&path).unwrap()));
    }
}
