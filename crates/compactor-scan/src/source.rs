//! Reading one directory: the scanner's own read and the seam for another source.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use crate::tree::Kind;

/// What the scanner needs to know about one directory entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawEntry {
    pub name: OsString,
    pub kind: Kind,
    /// Allocated bytes: `st_blocks * 512`.
    pub disk: u64,
    /// Byte length: `st_size`.
    pub logical: u64,
    pub nlink: u64,
    pub ino: u64,
    pub dev: u64,
}

impl RawEntry {
    pub(crate) fn from_metadata(name: OsString, metadata: &fs::Metadata) -> RawEntry {
        let file_type = metadata.file_type();
        let kind = if file_type.is_dir() {
            Kind::Directory
        } else if file_type.is_file() {
            Kind::File
        } else if file_type.is_symlink() {
            Kind::Symlink
        } else {
            Kind::Other
        };
        RawEntry {
            name,
            kind,
            disk: metadata.blocks() * 512,
            logical: metadata.len(),
            nlink: metadata.nlink(),
            ino: metadata.ino(),
            dev: metadata.dev(),
        }
    }
}

/// Another way to list a directory the scanner can't read itself. Milestone 08 implements it with
/// the root helper's "read directory" request.
pub trait DirSource: Send + Sync {
    /// Lists one directory, not recursive. Entries that vanish while reading are left out.
    fn read_dir(&self, path: &Path) -> io::Result<Vec<RawEntry>>;
}

/// The scanner's own read. Milestone 02 replaces it with `getattrlistbulk`.
pub(crate) fn read_dir(path: &Path) -> io::Result<Vec<RawEntry>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        // Does not follow symlinks. An entry that vanished since the listing is left out.
        if let Ok(metadata) = entry.metadata() {
            entries.push(RawEntry::from_metadata(entry.file_name(), &metadata));
        }
    }
    Ok(entries)
}
