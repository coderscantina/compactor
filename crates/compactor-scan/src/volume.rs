//! Volume figures for the window header and the "Not accounted for" row.

use std::ffi::CStr;
use std::io;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The figures of the volume a path lives on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub mount_point: PathBuf,
    pub capacity: u64,
    pub used: u64,
    /// Available to the user.
    pub free: u64,
    /// Space macOS can free on demand. `None` until it is read from the volume's resource values.
    pub purgeable: Option<u64>,
}

impl Volume {
    /// Reads the figures with `statfs`. On APFS, capacity and used are those of the container.
    pub fn of(path: &Path) -> io::Result<Volume> {
        let path = std::ffi::CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut stat = MaybeUninit::<libc::statfs>::uninit();
        // SAFETY: `path` is NUL terminated and `stat` is a valid out pointer.
        if unsafe { libc::statfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: statfs succeeded, so it filled the struct.
        let stat = unsafe { stat.assume_init() };
        let block = u64::from(stat.f_bsize);
        // SAFETY: the kernel NUL terminates f_mntonname.
        let mount_point = unsafe { CStr::from_ptr(stat.f_mntonname.as_ptr()) };
        Ok(Volume {
            mount_point: PathBuf::from(std::ffi::OsStr::from_bytes(mount_point.to_bytes())),
            capacity: stat.f_blocks * block,
            used: (stat.f_blocks - stat.f_bfree) * block,
            free: stat.f_bavail * block,
            purgeable: None,
        })
    }
}
