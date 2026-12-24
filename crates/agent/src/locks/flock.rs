//! The system's lock on an open file, which it lets go of when the process ends, however it ends.

use std::{fs::File, io};

#[derive(Clone, Copy)]
pub enum Kind {
    Shared,
    Exclusive,
}

#[cfg(unix)]
mod os {
    use std::{fs::File, io, os::fd::AsRawFd};

    use super::Kind;

    /// `Ok(false)`: another holder has it.
    pub fn try_lock(file: &File, kind: Kind) -> io::Result<bool> {
        let operation = match kind {
            Kind::Shared => libc::LOCK_SH,
            Kind::Exclusive => libc::LOCK_EX,
        } | libc::LOCK_NB;
        // SAFETY: the descriptor is open as long as `file` lives.
        if unsafe { libc::flock(file.as_raw_fd(), operation) } == 0 {
            return Ok(true);
        }
        let e = io::Error::last_os_error();
        match e.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(false),
            _ => Err(e),
        }
    }

    pub fn unlock(file: &File) {
        // SAFETY: the descriptor is open as long as `file` lives.
        unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) };
    }
}

#[cfg(windows)]
mod os {
    use std::{fs::File, io, os::windows::io::AsRawHandle};

    use windows_sys::Win32::{
        Foundation::{ERROR_IO_PENDING, ERROR_LOCK_VIOLATION},
        Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, UnlockFileEx},
        System::IO::{OVERLAPPED, OVERLAPPED_0, OVERLAPPED_0_0},
    };

    use super::Kind;

    /// A lock on Windows keeps others from reading what it covers. It covers one byte far behind
    /// the end, so a marker's text can still be read (see `running::markers`).
    fn far_behind() -> OVERLAPPED {
        OVERLAPPED {
            Anonymous: OVERLAPPED_0 {
                Anonymous: OVERLAPPED_0_0 {
                    Offset: 0,
                    OffsetHigh: 0x4000_0000,
                },
            },
            ..Default::default()
        }
    }

    /// `Ok(false)`: another holder has it.
    pub fn try_lock(file: &File, kind: Kind) -> io::Result<bool> {
        let exclusive = match kind {
            Kind::Shared => 0,
            Kind::Exclusive => LOCKFILE_EXCLUSIVE_LOCK,
        };
        let flags = exclusive | LOCKFILE_FAIL_IMMEDIATELY;
        // SAFETY: the handle is open as long as `file` lives, and the call returns at once, so
        // nothing uses the structure after it.
        if unsafe { LockFileEx(file.as_raw_handle(), flags, 0, 1, 0, &mut far_behind()) } != 0 {
            return Ok(true);
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error().map(|code| code as u32) {
            Some(ERROR_LOCK_VIOLATION | ERROR_IO_PENDING) => Ok(false),
            _ => Err(e),
        }
    }

    pub fn unlock(file: &File) {
        // SAFETY: as above.
        unsafe { UnlockFileEx(file.as_raw_handle(), 0, 1, 0, &mut far_behind()) };
    }
}

pub fn try_lock(file: &File, kind: Kind) -> io::Result<bool> {
    os::try_lock(file, kind)
}

pub fn unlock(file: &File) {
    os::unlock(file);
}
