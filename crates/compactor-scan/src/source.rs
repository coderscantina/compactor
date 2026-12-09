//! The seam for listing a directory through another source than the scanner's own read.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::BorrowedFd;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::attr::{BulkReader, Listing, Meta};
use crate::tree::{Kind, State};

/// What the scanner needs to know about one directory entry. Entries from another source carry no
/// modification time or clone id: their dates are unknown and their clones count at every path.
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
            modified: 0,
            clone: None,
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
/// helper's "read directory" request and its delete walk. Reads from the descriptor's current
/// offset to the end.
///
/// A name that isn't one [`plain_name`] is left out, because joined to a path or passed to
/// `openat` it would point somewhere else. Only a broken or crafted file system lists one. The
/// second value counts them.
pub fn read_dir_at(dir: BorrowedFd<'_>) -> io::Result<(Vec<RawEntry>, usize)> {
    crate::attr::disable_dataless_materialization();
    let mut reader = BulkReader::new();
    let mut listing = Listing::default();
    while reader.fill(dir, &mut listing)? > 0 {}
    let mut rejected = 0;
    let entries = listing
        .iter()
        .filter(|(name, _)| {
            let plain = plain_name(name);
            rejected += usize::from(!plain);
            plain
        })
        .map(|(name, meta)| RawEntry {
            name: OsStr::from_bytes(name).to_os_string(),
            kind: meta.kind,
            disk: meta.disk,
            logical: meta.logical,
            nlink: meta.nlink.into(),
            ino: meta.ino,
            dev: meta.dev,
        })
        .collect();
    Ok((entries, rejected))
}

/// Whether `name` names one entry inside a directory: not empty, not `.` or `..`, and without
/// `/` or NUL.
pub fn plain_name(name: &[u8]) -> bool {
    !matches!(name, b"" | b"." | b"..") && !name.iter().any(|byte| matches!(byte, b'/' | 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_names_pass() {
        for name in [
            &b"a"[..],
            b"...",
            b".hidden",
            b"a b",
            b"\xff\xfe",
            "ſ".as_bytes(),
        ] {
            assert!(plain_name(name), "{name:?}");
        }
        for name in [&b""[..], b".", b"..", b"/", b"a/b", b"../x", b"a\0b", b"\0"] {
            assert!(!plain_name(name), "{name:?}");
        }
    }
}
