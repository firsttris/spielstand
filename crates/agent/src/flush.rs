//! Onto the disk for good: what is written or renamed survives a power cut once these return.

use std::{fs::File, io, path::Path};

pub(crate) fn file(path: &Path) -> io::Result<()> {
    // Windows flushes only through a handle that may write.
    File::options()
        .read(true)
        .write(cfg!(windows))
        .open(path)?
        .sync_all()
}

/// The renames in `folder`. Windows has no such call: NTFS writes them to its own journal, and a
/// load cut off in between is settled by the agent's (see `journal`).
pub(crate) fn folder(folder: &Path) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    File::open(folder)?.sync_all()
}
