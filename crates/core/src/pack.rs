//! A version on the wire and on disk: one `.tar.zst`, entries named by portable path.

use std::{
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};
use spielstand_protocol::FileEntry;

mod capture;
mod extract;
mod validate;
pub use capture::{check_sources, fingerprints};
pub use extract::{read_files, unpack, unpack_to};
pub use validate::validate;

#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("entry {0} is not a safe relative name")]
    UnsafeEntry(String),
    #[error("entry {path} has hash {actual}, the manifest says {expected}")]
    HashMismatch {
        path: String,
        expected: String,
        actual: String,
    },
    #[error("the package misses {0}")]
    Missing(String),
    #[error("two files are named {0}")]
    Duplicate(String),
    #[error("source changed while taking a snapshot: {0}")]
    SourceChanged(String),
    #[error("invalid archive: {0}")]
    InvalidArchive(String),
}

/// A file to pack: where it lives now and its portable name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub portable: String,
    pub path: PathBuf,
}

/// The result of packing: the entries and the hashes that identify the version.
pub struct Packed {
    pub files: Vec<FileEntry>,
    pub content_hash: String,
    pub blob_sha256: String,
    pub blob_size: u64,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut file = File::open(path)?;
    // sha2 0.11 no longer implements io::Write
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Equal sets of files give equal hashes, whatever order they were found in.
pub fn content_hash(files: &[FileEntry]) -> String {
    let mut sorted: Vec<_> = files
        .iter()
        .map(|f| (f.path.as_str(), f.sha256.as_str()))
        .collect();
    sorted.sort();
    let mut hasher = Sha256::new();
    for (path, sha) in sorted {
        hasher.update(path.as_bytes());
        hasher.update([0]);
        hasher.update(sha.as_bytes());
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

/// Hash the files without packing them, to compare the disk with a known version.
pub fn describe(sources: &[Source]) -> io::Result<Vec<FileEntry>> {
    sources
        .iter()
        .map(|s| {
            Ok(FileEntry {
                path: s.portable.clone(),
                size: std::fs::metadata(&s.path)?.len(),
                sha256: sha256_file(&s.path)?,
            })
        })
        .collect()
}

/// Entry names inside the archive: the portable path with its anchor kept, made relative.
fn entry_name(portable: &str) -> String {
    format!("files/{}", portable.trim_start_matches('/'))
}

/// The name a file packed under a written-out Linux home (`files/var/home/<user>/…`) has since its
/// version's paths were made portable (`files/<home>/…`): the server rewrites stored file lists,
/// never the packages (`spielstand_server::home_paths`).
fn home_entry(name: &str) -> Option<String> {
    let path = format!("/{}", name.strip_prefix("files/")?);
    let portable = crate::portable::linux_home_to_portable(&path);
    (portable != path).then(|| entry_name(&portable))
}

/// A `..` segment leaves the package; a file name like `Slot..1.sav` does not.
fn climbs(name: &str) -> bool {
    name.split(['/', '\\']).any(|segment| segment == "..")
}

pub fn pack(sources: &[Source], out: &Path) -> Result<Packed, PackError> {
    capture::pack(sources, out, |_| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_bytes_and_hashes() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.sav");
        let b = dir.path().join("b.sav");
        std::fs::write(&a, b"alpha").unwrap();
        std::fs::write(&b, vec![7u8; 100_000]).unwrap();
        let sources = vec![
            Source {
                portable: "<home>/Game/a.sav".into(),
                path: a,
            },
            Source {
                portable: "<root:steam>/x/b.sav".into(),
                path: b,
            },
        ];
        let out = dir.path().join("v.tar.zst");
        let packed = pack(&sources, &out).unwrap();
        assert_eq!(packed.files.len(), 2);
        assert_eq!(packed.blob_sha256, sha256_file(&out).unwrap());

        let back = unpack(&out, &packed.files).unwrap();
        assert_eq!(back["<home>/Game/a.sav"], b"alpha");
        assert_eq!(back["<root:steam>/x/b.sav"].len(), 100_000);
    }

    #[test]
    fn content_hash_ignores_order() {
        let f = |p: &str, h: &str| FileEntry {
            path: p.into(),
            size: 1,
            sha256: h.into(),
        };
        assert_eq!(
            content_hash(&[f("a", "1"), f("b", "2")]),
            content_hash(&[f("b", "2"), f("a", "1")])
        );
        assert_ne!(content_hash(&[f("a", "1")]), content_hash(&[f("a", "2")]));
    }

    #[test]
    fn a_file_packed_under_a_written_out_home_is_found_by_its_portable_path() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.sav");
        std::fs::write(&a, b"alpha").unwrap();
        let out = dir.path().join("v.tar.zst");
        let packed = pack(
            &[Source {
                portable: "/var/home/tristan/.bs5/BS5Save_0.000".into(),
                path: a,
            }],
            &out,
        )
        .unwrap();
        let mut rewritten = packed.files.clone();
        rewritten[0].path = "<home>/.bs5/BS5Save_0.000".into();
        let back = unpack(&out, &rewritten).unwrap();
        assert_eq!(back["<home>/.bs5/BS5Save_0.000"], b"alpha");
        assert_eq!(
            unpack(&out, &packed.files).unwrap().len(),
            1,
            "the original list still works"
        );
        rewritten[0].sha256 = "0".repeat(64);
        assert!(
            matches!(unpack(&out, &rewritten), Err(PackError::HashMismatch { .. })),
            "the bytes are still checked"
        );
    }

    #[test]
    fn tampered_manifest_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.sav");
        std::fs::write(&a, b"alpha").unwrap();
        let out = dir.path().join("v.tar.zst");
        let mut packed = pack(
            &[Source {
                portable: "<home>/a.sav".into(),
                path: a,
            }],
            &out,
        )
        .unwrap();
        packed.files[0].sha256 = "00".into();
        assert!(matches!(
            unpack(&out, &packed.files),
            Err(PackError::HashMismatch { .. })
        ));
    }

    #[test]
    fn two_files_with_one_name_are_not_packed() {
        let dir = tempfile::tempdir().unwrap();
        let sources = ["a", "b"].map(|name| {
            let path = dir.path().join(name);
            std::fs::write(&path, name).unwrap();
            Source {
                portable: "<home>/save".into(),
                path,
            }
        });
        let out = dir.path().join("v.tar.zst");
        assert!(matches!(pack(&sources, &out), Err(PackError::Duplicate(name)) if name == "<home>/save"));
        assert!(!out.exists());
    }
}
