//! What tells whether a file is still the one it was: which file it is, its size and its times.
//!
//! The change time is set by the file system and cannot be put back by a program: Unix' `ctime`,
//! on Windows NTFS' own change time. This detects ordinary writes, not an application's
//! transaction or every write through a memory map.

use std::{
    fs::File,
    io,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    device: u64,
    inode: u64,
    pub size: u64,
    /// Seconds and nanoseconds since 1970.
    modified: (i64, i64),
    changed: (i64, i64),
}

fn time((seconds, nanos): (i64, i64)) -> SystemTime {
    UNIX_EPOCH + Duration::new(seconds.max(0) as u64, nanos.clamp(0, 999_999_999) as u32)
}

impl Stamp {
    /// Of the file or folder at `path`, through links.
    pub fn of(path: &Path) -> io::Result<Self> {
        os::of_path(path)
    }

    pub fn of_file(file: &File) -> io::Result<Self> {
        os::of_file(file)
    }

    /// Which file or folder it is: one deleted and made again is another.
    pub fn identity(&self) -> (u64, u64) {
        (self.device, self.inode)
    }

    /// When the file last changed, by the file system's clock.
    pub fn changed(&self) -> SystemTime {
        time(self.changed)
    }

    /// The later of that and the file's own modification time, which a program can set.
    pub fn last_touched(&self) -> SystemTime {
        self.changed().max(time(self.modified))
    }
}

#[cfg(unix)]
mod os {
    use std::{
        fs::{File, Metadata},
        io,
        os::unix::fs::MetadataExt,
        path::Path,
    };

    use super::Stamp;

    fn of(meta: &Metadata) -> Stamp {
        Stamp {
            device: meta.dev(),
            inode: meta.ino(),
            size: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
        }
    }

    pub fn of_path(path: &Path) -> io::Result<Stamp> {
        std::fs::metadata(path).map(|m| of(&m))
    }

    pub fn of_file(file: &File) -> io::Result<Stamp> {
        file.metadata().map(|m| of(&m))
    }
}

#[cfg(windows)]
mod os {
    use std::{
        fs::File,
        io,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        path::Path,
    };

    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FileBasicInfo,
        GetFileInformationByHandle, GetFileInformationByHandleEx,
    };

    use super::Stamp;

    /// Windows counts in 100 ns since 1601.
    fn since_1970(ticks: i64) -> (i64, i64) {
        const PER_SECOND: i64 = 10_000_000;
        const FROM_1601: i64 = 11_644_473_600;
        (
            ticks.div_euclid(PER_SECOND) - FROM_1601,
            ticks.rem_euclid(PER_SECOND) * 100,
        )
    }

    pub fn of_path(path: &Path) -> io::Result<Stamp> {
        // No access asked for: also for a file another program has to itself. The flag is what
        // opening a folder needs.
        let file = File::options()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?;
        of_file(&file)
    }

    pub fn of_file(file: &File) -> io::Result<Stamp> {
        let handle = file.as_raw_handle();
        let mut id = BY_HANDLE_FILE_INFORMATION::default();
        let mut basic = FILE_BASIC_INFO::default();
        // SAFETY: the handle is open as long as `file` lives; both structures are ours, and the
        // size given is that of the one passed.
        let ok = unsafe {
            GetFileInformationByHandle(handle, &mut id) != 0
                && GetFileInformationByHandleEx(
                    handle,
                    FileBasicInfo,
                    (&raw mut basic).cast(),
                    size_of::<FILE_BASIC_INFO>() as u32,
                ) != 0
        };
        if !ok {
            return Err(io::Error::last_os_error());
        }
        let wide = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
        Ok(Stamp {
            device: id.dwVolumeSerialNumber.into(),
            inode: wide(id.nFileIndexHigh, id.nFileIndexLow),
            size: wide(id.nFileSizeHigh, id.nFileSizeLow),
            modified: since_1970(basic.LastWriteTime),
            changed: since_1970(basic.ChangeTime),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamp_tells_a_file_that_changed_and_one_made_anew() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("save");
        std::fs::write(&path, "one").unwrap();
        let first = Stamp::of(&path).unwrap();
        assert_eq!(first, Stamp::of_file(&File::open(&path).unwrap()).unwrap());
        assert_eq!(first.size, 3);
        let age = SystemTime::now()
            .duration_since(first.changed())
            .unwrap_or_default();
        assert!(age < Duration::from_secs(60), "the clock starts in 1970: {age:?}");

        std::fs::write(&path, "two!").unwrap();
        let second = Stamp::of(&path).unwrap();
        assert_ne!(first, second);
        assert_eq!(first.identity(), second.identity(), "written over: the same file");

        let new = dir.path().join("new");
        std::fs::write(&new, "two!").unwrap();
        std::fs::rename(&new, &path).unwrap();
        assert_ne!(second.identity(), Stamp::of(&path).unwrap().identity());
    }

    #[test]
    fn a_time_put_back_by_a_program_does_not_hide_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("save");
        std::fs::write(&path, "one").unwrap();
        let long_ago = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        assert!(Stamp::of(&path).unwrap().last_touched() > long_ago);
    }

    #[test]
    fn a_folder_has_one_too() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Stamp::of(dir.path()).is_ok());
        assert!(Stamp::of(&dir.path().join("gone")).is_err());
    }
}
