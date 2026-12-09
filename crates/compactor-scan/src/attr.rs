//! Reading entries with `getattrlistbulk` (a whole directory) and `getattrlist` (one path).
//!
//! Sizes match `stat`: space on disk is `ATTR_FILE_ALLOCSIZE` (`st_blocks * 512`, all forks),
//! logical size is `ATTR_FILE_DATALENGTH` (`st_size`). Mount points are recognised by
//! `ATTR_DIR_MOUNTSTATUS`, because on macOS a mounted volume can report the same device id as
//! its parent (`/System/Volumes/Data` and `/`). APFS also returns each file's clone id and
//! whether all its blocks are shared, in the same read (`FSOPT_ATTR_CMN_EXTENDED`).

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::tree::{Kind, RuleId, State};

/// Valid only with `getattrlistbulk`. Missing from the libc crate.
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
/// An autofs trigger that mounts a volume when opened. Missing from the libc crate.
const DIR_MNTSTATUS_TRIGGER: u32 = 0x2;
// `fsobj_type_t` values from <sys/vnode.h>.
const VREG: u32 = 1;
const VDIR: u32 = 2;
const VLNK: u32 = 5;
/// From `ATTR_CMNEXT_EXT_FLAGS`: every block of the file is shared with another file.
const EF_SHARES_ALL_BLOCKS: u64 = 0x40;
/// Options of both reads: extended attributes, such as the clone id, travel in the fork group.
const OPTIONS: u32 = libc::FSOPT_ATTR_CMN_EXTENDED;

// `setiopolicy_np` constants from <sys/resource.h>. Missing from the libc crate.
const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: libc::c_int = 3;
const IOPOL_SCOPE_THREAD: libc::c_int = 1;
const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: libc::c_int = 1;

unsafe extern "C" {
    fn setiopolicy_np(iotype: libc::c_int, scope: libc::c_int, policy: libc::c_int) -> libc::c_int;
}

/// Prevents the current thread from downloading cloud-only (dataless) files or directories.
/// Accessing one returns `EDEADLK` instead of blocking on File Provider.
pub(crate) fn disable_dataless_materialization() {
    // SAFETY: `setiopolicy_np` takes plain integer constants and applies to the current thread.
    unsafe {
        setiopolicy_np(
            IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            IOPOL_SCOPE_THREAD,
            IOPOL_MATERIALIZE_DATALESS_FILES_OFF,
        );
    }
}

/// What the scanner keeps of one entry besides its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Meta {
    pub kind: Kind,
    /// `Ok`, or `OtherVolume` for a directory that is not descended, or `Linked` for a directory
    /// already visited at another path.
    pub state: State,
    pub nlink: u32,
    pub dev: u64,
    pub ino: u64,
    pub disk: u64,
    pub logical: u64,
    /// Modification time in seconds since 1970, 0 when unknown.
    pub modified: u32,
    /// The APFS clone id of a file whose blocks are all shared with another file. Files with the
    /// same id hold the same blocks.
    pub clone: Option<u64>,
    /// The reclaimable rule the walker matched this directory with.
    pub rule: Option<RuleId>,
}

/// Entries of one directory with their names in one shared buffer.
#[derive(Default)]
pub(crate) struct Listing {
    names: Vec<u8>,
    entries: Vec<(u32, u16, Meta)>,
}

impl Listing {
    pub fn clear(&mut self) {
        self.names.clear();
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds an entry. Fails when the names would pass 4 GB, or a name 64 KB, which the offsets
    /// can't hold. Nothing panics here: the root helper lists directories with this code.
    pub fn push(&mut self, name: &[u8], meta: Meta) -> io::Result<()> {
        let (Ok(start), Ok(len)) = (u32::try_from(self.names.len()), u16::try_from(name.len()))
        else {
            return Err(io::Error::other(
                "the directory lists too many or too long names",
            ));
        };
        self.names.extend_from_slice(name);
        self.entries.push((start, len, meta));
        Ok(())
    }

    pub fn get(&self, index: usize) -> (&[u8], &Meta) {
        let (start, len, meta) = &self.entries[index];
        let start = *start as usize;
        (&self.names[start..start + *len as usize], meta)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&[u8], &Meta)> {
        (0..self.len()).map(|index| self.get(index))
    }

    /// Whether an entry of this name is in the listing.
    pub fn contains(&self, name: &[u8]) -> bool {
        self.iter().any(|(other, _)| other == name)
    }

    pub fn set_rule(&mut self, index: usize, rule: RuleId) {
        self.entries[index].2.rule = Some(rule);
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&[u8], &mut Meta)> {
        let names = &self.names;
        self.entries.iter_mut().map(move |(start, len, meta)| {
            let start = *start as usize;
            (&names[start..start + *len as usize], meta)
        })
    }
}

fn attributes(bulk: bool) -> libc::attrlist {
    libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS
            | libc::ATTR_CMN_NAME
            | libc::ATTR_CMN_DEVID
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_MODTIME
            | libc::ATTR_CMN_FILEID
            | if bulk { ATTR_CMN_ERROR } else { 0 },
        volattr: 0,
        dirattr: libc::ATTR_DIR_MOUNTSTATUS | libc::ATTR_DIR_ALLOCSIZE,
        fileattr: libc::ATTR_FILE_LINKCOUNT
            | libc::ATTR_FILE_ALLOCSIZE
            | libc::ATTR_FILE_DATALENGTH,
        // EXT_FLAGS costs APFS a look at a cloned file's extents: about 10% more scan time on a
        // folder of pnpm projects, where most files are clones. Without it a clone's original
        // can't be told from a plain file.
        forkattr: libc::ATTR_CMNEXT_CLONEID | libc::ATTR_CMNEXT_EXT_FLAGS,
    }
}

/// Reads whole directories, reusing one buffer.
pub(crate) struct BulkReader {
    buf: Vec<u8>,
}

impl BulkReader {
    /// Room for about 1,500 entries per call.
    const BUFFER: usize = 128 * 1024;

    pub fn new() -> BulkReader {
        BulkReader {
            buf: vec![0; Self::BUFFER],
        }
    }

    /// Appends the next entries of the open directory `dir` to `listing`. Returns how many were
    /// read, zero once the directory is exhausted.
    pub fn fill(&mut self, dir: BorrowedFd<'_>, listing: &mut Listing) -> io::Result<usize> {
        let mut attrs = attributes(true);
        let count = loop {
            // SAFETY: `attrs` and `buf` are valid for the call and `buf.len()` is its size.
            let count = unsafe {
                libc::getattrlistbulk(
                    dir.as_raw_fd(),
                    (&raw mut attrs).cast(),
                    self.buf.as_mut_ptr().cast(),
                    self.buf.len(),
                    OPTIONS.into(),
                )
            };
            if count >= 0 {
                break count as usize;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        };
        let mut rest = &self.buf[..];
        for _ in 0..count {
            let Some(len) = read::<4>(rest, 0).map(u32::from_ne_bytes) else {
                break;
            };
            let Some(entry) = rest.get(..len as usize) else {
                break;
            };
            rest = &rest[len as usize..];
            if let Some((name, meta)) = parse(entry) {
                listing.push(name, meta)?;
            }
        }
        Ok(count)
    }
}

/// Reads one entry by path. `follow` follows a symlink in the last component. A path of
/// `PATH_MAX` bytes and more is read relative to its open parent.
pub(crate) fn stat(path: &Path, follow: bool) -> io::Result<Meta> {
    let parent = match path.parent() {
        Some(parent) if path.as_os_str().len() >= libc::PATH_MAX as usize => {
            Some(open_dir(parent, true)?)
        }
        _ => None,
    };
    let name = match (&parent, path.file_name()) {
        (Some(_), Some(name)) => c_path(Path::new(name))?,
        _ => c_path(path)?,
    };
    let mut attrs = attributes(false);
    // Room for the attributes and the longest name, 255 UTF-16 units as UTF-8.
    let mut buf = [0u8; 1024];
    let options = if follow {
        OPTIONS
    } else {
        OPTIONS | libc::FSOPT_NOFOLLOW
    };
    // SAFETY: `name` is NUL terminated, `attrs` and `buf` are valid for the call, and the
    // directory is open or AT_FDCWD.
    let result = unsafe {
        libc::getattrlistat(
            parent.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd),
            name.as_ptr(),
            (&raw mut attrs).cast(),
            buf.as_mut_ptr().cast(),
            buf.len(),
            options.into(),
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    let len = read::<4>(&buf, 0).map_or(0, u32::from_ne_bytes) as usize;
    let entry = buf.get(..len).ok_or(io::ErrorKind::InvalidData)?;
    parse(entry)
        .map(|(_, meta)| meta)
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Opens a direct child directory relative to an already open parent directory, without following
/// symlinks. Uses a stack buffer for the NUL-terminated name so common names allocate nothing.
pub(crate) fn open_dir_at(parent: BorrowedFd<'_>, name: &[u8]) -> io::Result<OwnedFd> {
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC | libc::O_NOFOLLOW;
    open_at_fd(parent.as_raw_fd(), name, flags)
}

/// Opens a file relative to an open directory without following symlinks.
pub(crate) fn open_file_at(parent: BorrowedFd<'_>, name: &[u8]) -> io::Result<OwnedFd> {
    let flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    open_at_fd(parent.as_raw_fd(), name, flags)
}

/// Opens a directory for reading. Paths of `PATH_MAX` bytes and more are opened in steps
/// relative to an open directory. `follow` follows a symlink in the last component.
pub(crate) fn open_dir(path: &Path, follow: bool) -> io::Result<OwnedFd> {
    let bytes = path.as_os_str().as_bytes();
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
    let last = if follow {
        flags
    } else {
        flags | libc::O_NOFOLLOW
    };
    let limit = libc::PATH_MAX as usize - 1;
    if bytes.len() <= limit {
        return open_at_fd(libc::AT_FDCWD, bytes, last);
    }
    let mut dir: Option<OwnedFd> = None;
    let mut rest = bytes;
    while rest.len() > limit {
        // The longest prefix that fits and ends at a separator. A name is at most 765 bytes.
        let cut = rest[..limit]
            .iter()
            .rposition(|byte| *byte == b'/')
            .filter(|cut| *cut > 0)
            .ok_or(io::ErrorKind::InvalidFilename)?;
        let parent_fd = dir.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
        dir = Some(open_at_fd(parent_fd, &rest[..cut], flags)?);
        rest = &rest[cut + 1..];
    }
    let parent_fd = dir.as_ref().map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
    open_at_fd(parent_fd, rest, last)
}

fn open_at_fd(dir: i32, path: &[u8], flags: i32) -> io::Result<OwnedFd> {
    if path.contains(&0) {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let mut stack = [0u8; 1024];
    let owned: CString;
    let ptr = if path.len() < stack.len() {
        stack[..path.len()].copy_from_slice(path);
        stack[path.len()] = 0;
        stack.as_ptr().cast()
    } else {
        owned = CString::new(path).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        owned.as_ptr()
    };
    loop {
        // SAFETY: `ptr` points to a NUL-terminated buffer live for the call, and `dir` is open
        // or `AT_FDCWD`.
        let fd = unsafe { libc::openat(dir, ptr, flags) };
        if fd >= 0 {
            // SAFETY: openat returned a new descriptor that nothing else owns.
            return Ok(unsafe { OwnedFd::from_raw_fd(fd) });
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub(crate) fn c_path(path: &Path) -> io::Result<CString> {
    CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

fn read<const N: usize>(buf: &[u8], at: usize) -> Option<[u8; N]> {
    buf.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// Parses one entry: its length, the returned attribute set, then the returned attributes in
/// bit order. Attributes that don't apply, like file sizes of a directory, are left out.
fn parse(entry: &[u8]) -> Option<(&[u8], Meta)> {
    let word = |at: usize| read::<4>(entry, at).map(u32::from_ne_bytes);
    // attribute_set_t: common, vol, dir, file, fork.
    let returned = [word(4)?, word(8)?, word(12)?, word(16)?, word(20)?];
    let mut at = 24;
    // The offset of the attribute if it was returned.
    let mut slot = |group: usize, bit: u32, size: usize| {
        (returned[group] & bit != 0).then(|| {
            at += size;
            at - size
        })
    };
    let name_at = slot(0, libc::ATTR_CMN_NAME, 8);
    let dev_at = slot(0, libc::ATTR_CMN_DEVID, 4);
    let type_at = slot(0, libc::ATTR_CMN_OBJTYPE, 4);
    let modified_at = slot(0, libc::ATTR_CMN_MODTIME, 16);
    let ino_at = slot(0, libc::ATTR_CMN_FILEID, 8);
    let error_at = slot(0, ATTR_CMN_ERROR, 4);
    let mount_at = slot(2, libc::ATTR_DIR_MOUNTSTATUS, 4);
    let dir_alloc_at = slot(2, libc::ATTR_DIR_ALLOCSIZE, 8);
    let nlink_at = slot(3, libc::ATTR_FILE_LINKCOUNT, 4);
    let alloc_at = slot(3, libc::ATTR_FILE_ALLOCSIZE, 8);
    let length_at = slot(3, libc::ATTR_FILE_DATALENGTH, 8);
    let clone_at = slot(4, libc::ATTR_CMNEXT_CLONEID, 8);
    let flags_at = slot(4, libc::ATTR_CMNEXT_EXT_FLAGS, 8);

    let u32_at = |at: Option<usize>| at.and_then(word).unwrap_or(0);
    let u64_at = |at: Option<usize>| {
        at.and_then(|at| read::<8>(entry, at))
            .map_or(0, u64::from_ne_bytes)
    };
    let name = match name_at {
        Some(at) => {
            let offset = i32::from_ne_bytes(read::<4>(entry, at)?);
            let len = word(at + 4)? as usize;
            let start = at.checked_add_signed(offset as isize)?;
            // The length counts the terminating NUL.
            entry.get(start..start + len.checked_sub(1)?)?
        }
        None => &[],
    };
    let kind = match u32_at(type_at) {
        VREG => Kind::File,
        VDIR => Kind::Directory,
        VLNK => Kind::Symlink,
        _ => Kind::Other,
    };
    let errored = u32_at(error_at) != 0;
    let mounted = u32_at(mount_at) & (libc::DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER) != 0;
    let (disk, logical) = match kind {
        _ if errored => (0, 0),
        Kind::Directory => (u64_at(dir_alloc_at), 0),
        _ => (u64_at(alloc_at), u64_at(length_at)),
    };
    // A `timespec`: seconds as i64, then nanoseconds.
    let modified = modified_at
        .and_then(|at| read::<8>(entry, at))
        .map_or(0, |secs| {
            u32::try_from(i64::from_ne_bytes(secs).max(0)).unwrap_or(u32::MAX)
        });
    let shares_all = u64_at(flags_at) & EF_SHARES_ALL_BLOCKS != 0;
    let clone = (kind == Kind::File && shares_all && !errored && clone_at.is_some())
        .then(|| u64_at(clone_at));
    let meta = Meta {
        kind,
        state: if kind == Kind::Directory && mounted {
            State::OtherVolume
        } else {
            State::Ok
        },
        nlink: u32_at(nlink_at).max(1),
        // dev_t is signed. Widened like std's `MetadataExt::dev`.
        dev: u32_at(dev_at) as i32 as u64,
        ino: u64_at(ino_at),
        disk,
        logical,
        modified,
        clone,
        rule: None,
    };
    Some((name, meta))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::fd::AsFd;
    use std::os::unix::fs::MetadataExt;

    fn list(path: &Path) -> Vec<(Vec<u8>, Meta)> {
        let dir = open_dir(path, true).unwrap();
        let mut reader = BulkReader::new();
        let mut listing = Listing::default();
        while reader.fill(dir.as_fd(), &mut listing).unwrap() > 0 {}
        let mut entries: Vec<_> = listing
            .iter()
            .map(|(name, meta)| (name.to_vec(), *meta))
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    #[test]
    fn bulk_and_single_reads_agree_with_lstat() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("file"), vec![1u8; 10_000]).unwrap();
        fs::hard_link(dir.path().join("file"), dir.path().join("link")).unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        std::os::unix::fs::symlink("file", dir.path().join("sym")).unwrap();
        let entries = list(dir.path());
        assert_eq!(entries.len(), 4);
        for (name, meta) in entries {
            let path = dir.path().join(std::ffi::OsStr::from_bytes(&name));
            let lstat = fs::symlink_metadata(&path).unwrap();
            assert_eq!(meta.ino, lstat.ino(), "{path:?}");
            assert_eq!(meta.dev, lstat.dev(), "{path:?}");
            assert_eq!(meta.disk, lstat.blocks() * 512, "{path:?}");
            if meta.kind != Kind::Directory {
                assert_eq!(meta.logical, lstat.len(), "{path:?}");
                assert_eq!(u64::from(meta.nlink), lstat.nlink(), "{path:?}");
            }
            assert_eq!(meta.state, State::Ok);
            assert_eq!(stat(&path, false).unwrap(), meta, "{path:?}");
        }
    }

    #[test]
    fn full_clones_share_an_id_and_times_match_lstat() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original");
        fs::write(&original, vec![7u8; 1 << 20]).unwrap();
        fs::write(dir.path().join("plain"), vec![7u8; 1 << 20]).unwrap();
        let (from, to) = (
            c_path(&original).unwrap(),
            c_path(&dir.path().join("clone")).unwrap(),
        );
        // SAFETY: both paths are NUL terminated.
        assert_eq!(unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), 0) }, 0);

        let entries = list(dir.path());
        let clone_of = |name: &[u8]| entries.iter().find(|(n, _)| n == name).unwrap().1.clone;
        assert!(
            clone_of(b"original").is_some(),
            "the temp folder is on APFS"
        );
        assert_eq!(clone_of(b"original"), clone_of(b"clone"));
        assert_eq!(clone_of(b"plain"), None);
        for (name, meta) in &entries {
            let lstat = fs::symlink_metadata(dir.path().join(std::ffi::OsStr::from_bytes(name)));
            assert_eq!(i64::from(meta.modified), lstat.unwrap().mtime());
        }
    }

    #[test]
    fn a_listing_past_its_offsets_fails_instead_of_panicking() {
        let mut listing = Listing::default();
        let meta = Meta {
            kind: Kind::File,
            state: State::Ok,
            nlink: 1,
            dev: 0,
            ino: 0,
            disk: 0,
            logical: 0,
            modified: 0,
            clone: None,
            rule: None,
        };
        assert!(listing.push(&vec![b'a'; 70_000], meta).is_err());
        assert!(listing.push(b"a", meta).is_ok());
        assert_eq!(listing.len(), 1);
    }

    #[test]
    fn mount_points_are_other_volumes() {
        // `/System/Volumes/Data` shares the device id of `/`, so only the mount status tells.
        let data = list(Path::new("/System/Volumes"))
            .into_iter()
            .find(|(name, _)| name == b"Data")
            .expect("macOS has a data volume");
        assert_eq!(data.1.state, State::OtherVolume);
        let usr = list(Path::new("/"))
            .into_iter()
            .find(|(name, _)| name == b"usr")
            .unwrap();
        assert_eq!(usr.1.state, State::Ok);
    }

    #[test]
    fn dataless_materialization_policy_applies_to_current_thread() {
        unsafe extern "C" {
            fn getiopolicy_np(iotype: libc::c_int, scope: libc::c_int) -> libc::c_int;
        }
        std::thread::spawn(|| {
            disable_dataless_materialization();
            // SAFETY: `getiopolicy_np` takes plain integer constants and reads this thread's policy.
            let policy = unsafe {
                getiopolicy_np(
                    IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
                    IOPOL_SCOPE_THREAD,
                )
            };
            assert_eq!(policy, IOPOL_MATERIALIZE_DATALESS_FILES_OFF);
        })
        .join()
        .unwrap();
    }
}
