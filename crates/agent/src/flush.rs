//! Onto the disk for good: what is written or renamed survives a power cut once these return.

use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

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
    #[cfg(test)]
    tests::SYNCED.with_borrow_mut(|synced| synced.push(folder.to_path_buf()));
    if cfg!(windows) {
        return Ok(());
    }
    File::open(folder)?.sync_all()
}

/// Everything in `input` as the file `path`, last changed at `modified`: a game that shows its saves
/// by time shows when each was played, not when it was loaded.
pub(crate) fn write(input: &mut dyn Read, modified: Option<SystemTime>, path: &Path) -> io::Result<()> {
    let mut file = File::create(path)?;
    io::copy(input, &mut file)?;
    // Some file systems keep no times, or not this one: the content is what counts.
    if let Some(modified) = modified {
        let _ = file.set_modified(modified);
    }
    file.sync_all()
}

/// [`write`] at each of `paths` that can be written, reading `input` once and to its end. Where that
/// fails nothing is left, and the others get theirs.
pub(crate) fn write_to_each(
    input: &mut dyn Read,
    modified: Option<SystemTime>,
    paths: &[PathBuf],
) -> io::Result<()> {
    let give_up = |path: &Path, e: io::Error| {
        tracing::warn!("{}: {e}", path.display());
        let _ = std::fs::remove_file(path);
    };
    let create = |path| File::create(path).map_err(|e| give_up(path, e)).ok();
    let mut files: Vec<(&PathBuf, File)> = paths.iter().filter_map(|p| Some((p, create(p)?))).collect();
    let mut bytes = vec![0; 64 * 1024];
    loop {
        let n = match input.read(&mut bytes) {
            Ok(0) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            n => n?,
        };
        files.retain_mut(|(path, file)| file.write_all(&bytes[..n]).map_err(|e| give_up(path, e)).is_ok());
    }
    for (path, file) in files {
        if let Some(modified) = modified {
            let _ = file.set_modified(modified);
        }
        if let Err(e) = file.sync_all() {
            give_up(path, e);
        }
    }
    Ok(())
}

/// Creates `dir` with the folders it lies in. Returns the ones a new name is in, which only
/// [`folder`] makes last.
pub(crate) fn create_folders(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let new = dir
        .ancestors()
        .take_while(|d| !d.as_os_str().is_empty() && !d.exists());
    let holders = new.filter_map(Path::parent).map(Path::to_path_buf).collect();
    std::fs::create_dir_all(dir)?;
    Ok(holders)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::{cell::RefCell, path::PathBuf};

    thread_local! {
        /// The folders this thread had written to the disk.
        pub(crate) static SYNCED: RefCell<Vec<PathBuf>> = const { RefCell::new(vec![]) };
    }
}
