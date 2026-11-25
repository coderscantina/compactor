//! Opening and removing files without following a symlink, relative to open directories. The
//! helper's requests and the app's own permanent delete both go through here.
//!
//! A path is opened from `/` one component at a time with `O_NOFOLLOW | O_DIRECTORY`, so a
//! symlink anywhere in it fails the open. [`remove_dir`] walks a directory the same way: each
//! child directory is opened relative to its open parent, must still have the device and inode
//! its listing reported and the device of the top directory, and must not be a mount point, or
//! it is left and reported. Everything is removed with `unlinkat`, which never follows a link
//! in the last component, so a folder swapped for a link mid-walk can't redirect the delete.

use std::ffi::{CString, OsStr, OsString};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use compactor_scan::Kind;

use crate::protocol::Failure;

/// A directory's or file's identity: device and inode.
pub type Identity = (u64, u64);

const DIR_FLAGS: i32 = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
/// An autofs trigger that mounts a volume when opened. Missing from the libc crate.
const DIR_MNTSTATUS_TRIGGER: u32 = 0x2;

/// The components of a plain absolute path. `/` has none.
pub fn components(path: &Path) -> Result<Vec<&OsStr>, Failure> {
    let bytes = path.as_os_str().as_bytes();
    let Some(rest) = bytes.strip_prefix(b"/") else {
        return Err(Failure::new(libc::EINVAL, "Not an absolute path"));
    };
    if rest.is_empty() {
        return Ok(Vec::new());
    }
    rest.split(|byte| *byte == b'/')
        .map(|part| match part {
            b"" | b"." | b".." => Err(Failure::new(libc::EINVAL, "Not a plain absolute path")),
            part if part.contains(&0) => Err(Failure::new(libc::EINVAL, "Not a valid path")),
            part => Ok(OsStr::from_bytes(part)),
        })
        .collect()
}

/// The directories from `/` down to the last of `parts`, opened without following links.
pub struct Walk {
    /// The identity of `/` and of each directory opened after it.
    pub chain: Vec<Identity>,
    /// The last directory opened.
    pub dir: OwnedFd,
}

/// Opens `/` and then each of `parts` in turn as a directory, never following a symlink.
pub fn open_dirs(parts: &[&OsStr]) -> Result<Walk, Failure> {
    let mut dir = open_at(None, OsStr::new("/")).map_err(|error| Failure::os(&error))?;
    let mut chain = vec![identity(&dir).map_err(|error| Failure::os(&error))?];
    for part in parts {
        dir = open_at(Some(&dir), part).map_err(|error| match error.raw_os_error() {
            Some(libc::ELOOP) | Some(libc::ENOTDIR) => {
                Failure::new(libc::ELOOP, "Refused: the path goes through a symlink")
            }
            _ => Failure::os(&error),
        })?;
        chain.push(identity(&dir).map_err(|error| Failure::os(&error))?);
    }
    Ok(Walk { chain, dir })
}

/// Opens a directory `name` inside `dir`, or the absolute path `name` without one. Never
/// follows a symlink in the last component.
pub fn open_at(dir: Option<&OwnedFd>, name: &OsStr) -> io::Result<OwnedFd> {
    let name = c_name(name)?;
    let dir = dir.map_or(libc::AT_FDCWD, AsRawFd::as_raw_fd);
    loop {
        // SAFETY: a NUL-terminated name and an open directory or AT_FDCWD.
        let fd = unsafe { libc::openat(dir, name.as_ptr(), DIR_FLAGS) };
        if fd >= 0 {
            // SAFETY: a new descriptor nothing else owns.
            return Ok(unsafe { OwnedFd::from_raw_fd(fd) });
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

pub fn c_name(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

pub fn identity(fd: &OwnedFd) -> io::Result<Identity> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: an open descriptor and room for one stat.
    if unsafe { libc::fstat(fd.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fstat filled it.
    let stat = unsafe { stat.assume_init() };
    Ok((stat.st_dev as u64, stat.st_ino))
}

/// What `fstatat` without following links says about `name` in `dir`.
pub struct Target {
    pub identity: Identity,
    pub is_dir: bool,
}

pub fn stat_at(dir: &OwnedFd, name: &OsStr) -> io::Result<Target> {
    let name = c_name(name)?;
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: an open directory, a NUL-terminated name and room for one stat.
    let result = unsafe {
        libc::fstatat(
            dir.as_raw_fd(),
            name.as_ptr(),
            stat.as_mut_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fstatat filled it.
    let stat = unsafe { stat.assume_init() };
    Ok(Target {
        identity: (stat.st_dev as u64, stat.st_ino),
        is_dir: stat.st_mode & libc::S_IFMT == libc::S_IFDIR,
    })
}

/// Whether an open directory is the root of a mounted volume or an autofs trigger. Only the
/// mount status tells: `/System/Volumes/Data` has the device id of `/`.
pub fn is_mount_point(dir: BorrowedFd<'_>) -> io::Result<bool> {
    let mut attrs = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: 0,
        dirattr: libc::ATTR_DIR_MOUNTSTATUS,
        fileattr: 0,
        forkattr: 0,
    };
    // The length of the returned data, then the mount status.
    let mut buf = [0u32; 2];
    // SAFETY: an open descriptor, and `buf` is valid for its size.
    let result = unsafe {
        libc::fgetattrlist(
            dir.as_raw_fd(),
            (&raw mut attrs).cast(),
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf),
            0,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf[1] & (libc::DIR_MNTSTATUS_MNTPOINT | DIR_MNTSTATUS_TRIGGER) != 0)
}

/// The soft descriptor limit a delete raises the process to, capped by the hard limit. The walk
/// holds one descriptor per level, and launchd's default of 256 stops near 250 levels.
const FD_LIMIT: libc::rlim_t = 10_240;

/// Raises the soft limit on open descriptors to [`FD_LIMIT`] or the hard limit, whichever is
/// lower. Never lowers it.
pub fn raise_fd_limit() {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: room for one rlimit.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return;
    }
    let wanted = FD_LIMIT.min(limit.rlim_max);
    if limit.rlim_cur < wanted {
        limit.rlim_cur = wanted;
        // SAFETY: a valid rlimit. A failure leaves the old limit, and a deep walk reports
        // EMFILE.
        unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) };
    }
}

/// What a removal did: how many entries went and the first failure, if any.
#[derive(Debug, Default)]
pub struct Removal {
    pub removed: u64,
    pub failure: Option<Failure>,
}

impl Removal {
    fn fail(&mut self, failure: Failure) {
        self.failure.get_or_insert(failure);
    }

    fn count(&mut self, result: Result<(), Failure>) {
        match result {
            Ok(()) => self.removed += 1,
            Err(failure) if failure.errno == libc::ENOENT => {}
            Err(failure) => self.fail(failure),
        }
    }

    pub fn result(self) -> Result<(), Failure> {
        self.failure.map_or(Ok(()), Err)
    }
}

/// Removes the entry `name` in `dir` that isn't a directory, a symlink as the link itself.
pub fn unlink(dir: &OwnedFd, name: &OsStr, flags: i32) -> Result<(), Failure> {
    let c_name = c_name(name).map_err(|error| Failure::os(&error))?;
    // SAFETY: an open directory and a NUL-terminated name. unlinkat never follows a link in
    // the last component.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), c_name.as_ptr(), flags) } == 0 {
        Ok(())
    } else {
        Err(Failure::os(&io::Error::last_os_error()))
    }
}

pub fn another_volume() -> Failure {
    Failure::new(libc::EXDEV, "Refused: another volume is mounted there")
}

fn stopped() -> Failure {
    Failure::new(libc::EINTR, "Stopped")
}

/// Removes the directory `name` in `parent`, which must still be `expected`, and everything in
/// it that is on its volume. Goes on past failures and reports the first. Stops between
/// entries once `cancel` is set. An entry that is already gone counts as removed. Holds one
/// descriptor per level: call [`raise_fd_limit`] first for deep trees.
pub fn remove_dir(
    parent: &OwnedFd,
    name: &OsStr,
    expected: Identity,
    cancel: &AtomicBool,
) -> Removal {
    remove_dir_with(parent, name, expected, cancel, |_, _| {})
}

/// [`remove_dir`], calling `before_open` with each listed child directory right before it is
/// opened, so a test can change the tree between the listing and the descent.
fn remove_dir_with(
    parent: &OwnedFd,
    name: &OsStr,
    expected: Identity,
    cancel: &AtomicBool,
    mut before_open: impl FnMut(&OwnedFd, &OsStr),
) -> Removal {
    let mut removal = Removal::default();
    let dev = expected.0;
    let root = open_child(parent, name, expected, dev)
        .and_then(|root| Level::open(root, None, &mut removal));
    // Each level: an open directory, the entries left to remove and its name in the level
    // above. The heap holds the depth, not the stack.
    let mut levels = match root {
        Ok(root) => vec![root],
        Err(failure) => {
            removal.fail(failure);
            return removal;
        }
    };
    while let Some(level) = levels.last_mut() {
        if cancel.load(Ordering::Relaxed) {
            removal.fail(stopped());
            return removal;
        }
        let Some(entry) = level.entries.pop() else {
            let done = levels.pop().expect("a level is open");
            if let (Some(name), Some(above)) = (done.name, levels.last()) {
                drop(done.dir);
                removal.count(unlink(&above.dir, &name, libc::AT_REMOVEDIR));
            }
            continue;
        };
        if entry.kind != Kind::Directory {
            removal.count(unlink(&level.dir, &entry.name, 0));
            continue;
        }
        before_open(&level.dir, &entry.name);
        let child = open_child(&level.dir, &entry.name, (entry.dev, entry.ino), dev)
            .and_then(|child| Level::open(child, Some(entry.name), &mut removal));
        match child {
            Ok(child) => levels.push(child),
            Err(failure) if failure.errno == libc::ENOENT => {}
            Err(failure) => removal.fail(failure),
        }
    }
    if removal.failure.is_none() {
        removal.count(unlink(parent, name, libc::AT_REMOVEDIR));
    }
    removal
}

struct Level {
    dir: OwnedFd,
    entries: Vec<compactor_scan::RawEntry>,
    name: Option<OsString>,
}

impl Level {
    /// Lists `dir`. A name that isn't a plain file name is left in place and reported, so the
    /// folder holding it stays too.
    fn open(dir: OwnedFd, name: Option<OsString>, removal: &mut Removal) -> Result<Level, Failure> {
        let (entries, rejected) =
            compactor_scan::read_dir_at(dir.as_fd()).map_err(|error| Failure::os(&error))?;
        if rejected > 0 {
            removal.fail(not_plain());
        }
        Ok(Level { dir, entries, name })
    }
}

fn not_plain() -> Failure {
    Failure::new(
        libc::EINVAL,
        "Refused: the file system listed a name that isn't a plain file name",
    )
}

/// Opens a child directory without following a link and checks it is still the directory
/// that was listed, on the volume `dev`, and not a mount point.
fn open_child(
    dir: &OwnedFd,
    name: &OsStr,
    expected: Identity,
    dev: u64,
) -> Result<OwnedFd, Failure> {
    let child = open_at(Some(dir), name).map_err(|error| match error.raw_os_error() {
        Some(libc::ELOOP) | Some(libc::ENOTDIR) => Failure::new(
            libc::ELOOP,
            "Refused: a folder was replaced by a link while deleting",
        ),
        _ => Failure::os(&error),
    })?;
    // A listing reports a mount point with the identity of the folder below it, so the volume
    // is checked first.
    let identity = identity(&child).map_err(|error| Failure::os(&error))?;
    if identity.0 != dev || is_mount_point(child.as_fd()).unwrap_or(true) {
        return Err(another_volume());
    }
    if identity != expected {
        return Err(Failure::new(
            libc::EAGAIN,
            "Refused: a folder changed while deleting",
        ));
    }
    Ok(child)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        (dir, root)
    }

    /// The open parent of `path` and the identity of `path`, which is named `a`.
    fn parent_of(path: &Path) -> (OwnedFd, Identity) {
        let parts = components(path).unwrap();
        let (name, parents) = parts.split_last().unwrap();
        let dir = open_dirs(parents).unwrap().dir;
        let target = stat_at(&dir, name).unwrap();
        (dir, target.identity)
    }

    /// The tree `a/b/inner` next to `outside/precious`, which must survive.
    fn tree(root: &Path) {
        fs::create_dir_all(root.join("a/b/inner")).unwrap();
        fs::write(root.join("a/b/inner/file"), b"x").unwrap();
        fs::write(root.join("a/loose"), b"x").unwrap();
        fs::create_dir(root.join("outside")).unwrap();
        fs::write(root.join("outside/precious"), b"keep").unwrap();
    }

    #[test]
    fn a_folder_swapped_for_a_link_between_listing_and_descent_is_not_followed() {
        let (_dir, root) = fixture();
        tree(&root);
        let (parent, identity) = parent_of(&root.join("a"));
        let name = OsStr::new("a");
        // Right after `a` was listed, `a/b` becomes a link to `outside`, as another user with
        // write access to `a` could do while the delete runs.
        let mut swapped = false;
        let removal = remove_dir_with(
            &parent,
            name,
            identity,
            &AtomicBool::new(false),
            |_, child| {
                if child == "b" && !swapped {
                    swapped = true;
                    fs::rename(root.join("a/b"), root.join("moved")).unwrap();
                    std::os::unix::fs::symlink(root.join("outside"), root.join("a/b")).unwrap();
                }
            },
        );
        assert!(swapped);
        assert_eq!(removal.failure.unwrap().errno, libc::ELOOP);
        assert_eq!(fs::read(root.join("outside/precious")).unwrap(), b"keep");
        assert!(root.join("moved/inner/file").exists());
        assert!(!root.join("a/loose").exists());
    }

    #[test]
    fn a_folder_replaced_by_another_folder_is_left() {
        let (_dir, root) = fixture();
        tree(&root);
        let (parent, identity) = parent_of(&root.join("a"));
        let name = OsStr::new("a");
        let removal = remove_dir_with(
            &parent,
            name,
            identity,
            &AtomicBool::new(false),
            |_, child| {
                if child == "b" && root.join("a/b/inner").exists() {
                    fs::rename(root.join("a/b"), root.join("moved")).unwrap();
                    fs::create_dir(root.join("a/b")).unwrap();
                }
            },
        );
        assert_eq!(removal.failure.unwrap().errno, libc::EAGAIN);
        assert!(root.join("a/b").exists());
        assert!(root.join("moved/inner/file").exists());
    }

    #[test]
    fn a_tree_goes_and_a_cancel_stops_it() {
        let (_dir, root) = fixture();
        tree(&root);
        let (parent, identity) = parent_of(&root.join("a"));
        let name = OsStr::new("a");
        let removal = remove_dir(&parent, name, identity, &AtomicBool::new(true));
        assert_eq!(removal.failure.unwrap().errno, libc::EINTR);
        assert!(root.join("a/b/inner/file").exists());
        let removal = remove_dir(&parent, name, identity, &AtomicBool::new(false));
        assert!(removal.failure.is_none());
        assert_eq!(removal.removed, 5);
        assert!(!root.join("a").exists());
        assert!(root.join("outside/precious").exists());
    }
}
