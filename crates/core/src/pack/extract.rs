//! Read the files of a package back, each checked against the manifest's hash.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use sha2::{Digest, Sha256};
use spielstand_protocol::FileEntry;

use super::{PackError, capture::HashingReader, climbs, entry_name, home_entry};

/// When the file was last changed on the PC that packed it; `None`: not known.
fn modified(header: &tar::Header) -> Option<SystemTime> {
    let seconds = header.mtime().ok().filter(|s| *s > 0)?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))
}

/// Hands the files `wanted` of a package that holds `stored` to `take` as they are read, with the
/// time each was last changed; other
/// entries are passed over. All of `stored` tells which file an entry is, by its name or by the one
/// it has since its home became portable. A file is checked only after `take` had it, so what it
/// kept counts only if this succeeds.
pub fn read_files(
    blob: &Path,
    stored: &[FileEntry],
    wanted: &[FileEntry],
    mut take: impl FnMut(&FileEntry, Option<SystemTime>, &mut dyn Read) -> io::Result<()>,
) -> Result<(), PackError> {
    let decoder = zstd::Decoder::new(File::open(blob)?)?;
    let mut archive = tar::Archive::new(decoder);
    let by_entry: BTreeMap<String, &FileEntry> = stored.iter().map(|f| (entry_name(&f.path), f)).collect();
    let wanted: BTreeSet<&str> = wanted.iter().map(|f| f.path.as_str()).collect();
    let mut done: BTreeSet<&str> = BTreeSet::new();
    for entry in archive.entries()? {
        let entry = entry?;
        let name = entry.path()?.to_string_lossy().to_string();
        if climbs(&name) {
            return Err(PackError::UnsafeEntry(name));
        }
        let Some(meta) = by_entry.get(&name).or_else(|| by_entry.get(&home_entry(&name)?)) else {
            continue;
        };
        if !wanted.contains(meta.path.as_str()) || !done.insert(&meta.path) {
            continue;
        }
        let modified = modified(entry.header());
        let mut input = HashingReader {
            reader: entry,
            hash: Sha256::new(),
            size: 0,
        };
        take(meta, modified, &mut input)?;
        let actual = hex::encode(input.hash.finalize());
        if actual != meta.sha256 {
            return Err(PackError::HashMismatch {
                path: meta.path.clone(),
                expected: meta.sha256.clone(),
                actual,
            });
        }
    }
    match wanted.difference(&done).next() {
        Some(missing) => Err(PackError::Missing(missing.to_string())),
        None => Ok(()),
    }
}

/// Read every file of a package into memory, checked against the manifest's hashes.
pub fn unpack(blob: &Path, expected: &[FileEntry]) -> Result<BTreeMap<String, Vec<u8>>, PackError> {
    let mut out = BTreeMap::new();
    read_files(blob, expected, expected, |meta, _, input| {
        let mut bytes = Vec::with_capacity(meta.size as usize);
        input.read_to_end(&mut bytes)?;
        out.insert(meta.path.clone(), bytes);
        Ok(())
    })?;
    Ok(out)
}

/// Write the files `wanted` of a package that holds `stored` into the empty folder `dir`, checked against their
/// hashes, without holding one in memory. Returns where each lies, by its portable path.
pub fn unpack_to(
    blob: &Path,
    stored: &[FileEntry],
    wanted: &[FileEntry],
    dir: &Path,
) -> Result<BTreeMap<String, PathBuf>, PackError> {
    let mut out = BTreeMap::new();
    read_files(blob, stored, wanted, |meta, _, input| {
        let path = dir.join(out.len().to_string());
        io::copy(input, &mut File::create_new(&path)?)?;
        out.insert(meta.path.clone(), path);
        Ok(())
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{Packed, Source, pack};

    fn packed(dir: &Path, files: &[(&str, &[u8])]) -> (Packed, PathBuf) {
        let sources: Vec<Source> = files
            .iter()
            .enumerate()
            .map(|(i, (name, bytes))| {
                let path = dir.join(format!("source-{i}"));
                std::fs::write(&path, bytes).unwrap();
                Source {
                    portable: format!("<home>/{name}"),
                    path,
                }
            })
            .collect();
        let blob = dir.join("v.tar.zst");
        (pack(&sources, &blob).unwrap(), blob)
    }

    #[test]
    fn only_the_wanted_files_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let big = vec![7u8; 300_000];
        let (packed, blob) = packed(dir.path(), &[("a/x", b"one"), ("b/x", &big), ("c", b"")]);
        let to = tempfile::tempdir().unwrap();
        let files = unpack_to(&blob, &packed.files, &packed.files[1..], to.path()).unwrap();
        assert_eq!(std::fs::read(&files["<home>/b/x"]).unwrap(), big);
        assert_eq!(std::fs::read(&files["<home>/c"]).unwrap(), b"");
        assert_eq!(files.len(), 2);
        assert_eq!(std::fs::read_dir(to.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_file_with_other_bytes_or_none_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (packed, blob) = packed(dir.path(), &[("a", b"one")]);
        let mut wanted = packed.files.clone();
        wanted[0].sha256 = "0".repeat(64);
        let to = tempfile::tempdir().unwrap();
        assert!(matches!(
            unpack_to(&blob, &wanted, &wanted, to.path()),
            Err(PackError::HashMismatch { .. })
        ));
        wanted[0].path = "<home>/other".into();
        assert!(matches!(
            unpack_to(&blob, &wanted, &wanted, to.path()),
            Err(PackError::Missing(_))
        ));
    }
}
