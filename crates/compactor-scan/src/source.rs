//! The seam for listing a directory through another source than the scanner's own read.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::BorrowedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::attr::{BulkReader, Listing, Meta};
use crate::tree::{Kind, State};

/// What the scanner needs to know about one directory entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEntry {
    pub name: OsString,
    pub kind: Kind,
    /// Allocated bytes of all forks: `st_blocks * 512`.
    pub disk: u64,
    /// Byte length: `st_size`.
    pub logical: u64,
    pub nlink: u64,
    pub ino: u64,
    pub dev: u64,
}

impl RawEntry {
    /// A directory on another device than the scan's root is marked as another volume when it is
    /// inserted.
    pub(crate) fn meta(&self) -> Meta {
        Meta {
            kind: self.kind,
            state: State::Ok,
            nlink: u32::try_from(self.nlink).unwrap_or(u32::MAX),
            dev: self.dev,
            ino: self.ino,
            disk: self.disk,
            logical: self.logical,
            rule: None,
        }
    }
}

/// Another way to list a directory the scanner can't read itself. Milestone 08 implements it with
/// the root helper's "read directory" request.
pub trait DirSource: Send + Sync {
    /// Lists one directory, not recursive. Entries that vanish while reading are left out.
    fn read_dir(&self, path: &Path) -> io::Result<Vec<RawEntry>>;
}

/// Lists the open directory `dir` with the scanner's own `getattrlistbulk` read, for the root
/// helper's "read directory" request. Reads from the descriptor's current offset to the end.
pub fn read_dir_at(dir: BorrowedFd<'_>) -> io::Result<Vec<RawEntry>> {
    let mut reader = BulkReader::new();
    let mut listing = Listing::default();
    while reader.fill(dir, &mut listing)? > 0 {}
    Ok(listing
        .iter()
        .map(|(name, meta)| RawEntry {
            name: OsStr::from_bytes(name).to_os_string(),
            kind: meta.kind,
            disk: meta.disk,
            logical: meta.logical,
            nlink: meta.nlink.into(),
            ino: meta.ino,
            dev: meta.dev,
        })
        .collect())
}
