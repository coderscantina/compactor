//! Moving to the Trash and deleting for good, the only code that removes files. The basket's
//! apply is its one caller.

use std::ffi::{CStr, CString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};

use compactor_helper::protocol::Failure;
use compactor_helper::walk;
use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSError, NSFileManager, NSPOSIXErrorDomain, NSURL, NSUnderlyingErrorKey};

/// Whether the user can remove an item themselves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    Removable,
    /// Only the root helper of milestone 08 could remove it.
    NeedsHelper(&'static str),
    Gone,
}

/// Checks what [`trash`] and [`delete`] need: write access to the folder the item is in and the
/// item owned by the user. Contents owned by others only show up as failures while deleting.
pub fn access(path: &Path) -> Access {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        // Inside a folder the user can't search: only the helper sees it.
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            return Access::NeedsHelper("Inside a folder you can't open");
        }
        Err(_) => return Access::Gone,
    };
    let Some(parent) = path
        .parent()
        .and_then(|parent| CString::new(parent.as_os_str().as_bytes()).ok())
    else {
        return Access::NeedsHelper("No folder to remove it from");
    };
    // SAFETY: a valid C string; access(2) and geteuid(2) only read.
    let (writable, user) = unsafe {
        (
            libc::access(parent.as_ptr(), libc::W_OK) == 0,
            libc::geteuid(),
        )
    };
    if !writable {
        Access::NeedsHelper("No write access to its folder")
    } else if metadata.uid() != user {
        Access::NeedsHelper("Owned by another user")
    } else {
        Access::Removable
    }
}

/// Moves an item to the Trash of its volume with `NSFileManager`, as Finder does. Returns where
/// it went.
pub fn trash(path: &Path) -> io::Result<PathBuf> {
    let bytes = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    autoreleasepool(|_| {
        let is_dir = std::fs::symlink_metadata(path)?.is_dir();
        // SAFETY: a valid, NUL-terminated path that outlives the call.
        let url = unsafe {
            NSURL::fileURLWithFileSystemRepresentation_isDirectory_relativeToURL(
                NonNull::new_unchecked(bytes.as_ptr().cast_mut()),
                is_dir,
                None,
            )
        };
        let mut resulting: Option<Retained<NSURL>> = None;
        NSFileManager::defaultManager()
            .trashItemAtURL_resultingItemURL_error(&url, Some(&mut resulting))
            .map_err(|error| io_error(&error))?;
        let resulting = resulting.ok_or_else(|| io::Error::other("the Trash gave no location"))?;
        // SAFETY: NSURL returns a NUL-terminated path that lives as long as the URL.
        let location = unsafe { CStr::from_ptr(resulting.fileSystemRepresentation().as_ptr()) };
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(
            location.to_bytes(),
        )))
    })
}

/// Why a permanent delete stopped short.
#[derive(Debug)]
pub struct Incomplete {
    /// The first error, or `Interrupted` after a cancel.
    pub error: io::Error,
    /// Whether anything below the item was removed, so its folder needs a rescan.
    pub partial: bool,
}

/// Deletes an item for good. Symlinks are removed, never followed. A folder's contents go
/// first; an entry that can't be removed is skipped and the rest still goes. `cancel` stops
/// between entries.
///
/// Every open is relative to an open folder and never follows a link (the walk of
/// `compactor_helper::walk`, which the root helper uses too), so someone who can write inside
/// the folder can't swap a subfolder for a link and redirect the delete to their victim's
/// files. The delete stays on the item's volume.
pub fn delete(path: &Path, cancel: &AtomicBool) -> Result<(), Incomplete> {
    let incomplete = |failure: Failure, removed: u64| Incomplete {
        error: failure.into(),
        partial: removed > 0,
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(Incomplete {
            error: io::ErrorKind::Interrupted.into(),
            partial: false,
        });
    }
    // The walk holds one descriptor per level of the folder.
    walk::raise_fd_limit();
    let parts = walk::components(path).map_err(|failure| incomplete(failure, 0))?;
    let Some((name, parents)) = parts.split_last() else {
        return Err(incomplete(
            Failure::new(libc::EINVAL, "Not a removable path"),
            0,
        ));
    };
    let parent = walk::open_dirs(parents)
        .map_err(|failure| incomplete(failure, 0))?
        .dir;
    let target = match walk::stat_at(&parent, name) {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(incomplete(Failure::os(&error), 0)),
    };
    if !target.is_dir {
        return walk::unlink(&parent, name, 0).map_err(|failure| incomplete(failure, 0));
    }
    let removal = walk::remove_dir(&parent, name, target.identity, cancel);
    match removal.failure {
        None => Ok(()),
        Some(failure) => Err(incomplete(failure, removal.removed)),
    }
}

/// Deletes an item the Trash holds, by the path [`trash`] returned. Refuses any path that isn't
/// inside a Trash folder (`~/.Trash`, or `.Trashes` on other volumes).
pub fn delete_from_trash(path: &Path) -> io::Result<()> {
    let in_trash = path
        .components()
        .any(|part| matches!(part.as_os_str().to_str(), Some(".Trash" | ".Trashes")));
    if !in_trash {
        return Err(io::Error::other("not in the Trash"));
    }
    delete(path, &AtomicBool::new(false)).map_err(|incomplete| incomplete.error)
}

/// Opens the Trash in Finder.
pub fn open_trash() -> io::Result<()> {
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("no home folder"))?;
    let status = std::process::Command::new("/usr/bin/open")
        .arg(Path::new(&home).join(".Trash"))
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("open failed ({status})")))
    }
}

/// An `io::Error` from an `NSError`, with the POSIX code when Foundation passes one on.
fn io_error(error: &NSError) -> io::Error {
    // SAFETY: the extern statics are constant strings of Foundation.
    let (posix, underlying_key) = unsafe { (NSPOSIXErrorDomain, NSUnderlyingErrorKey) };
    if &*error.domain() == posix {
        return io::Error::from_raw_os_error(error.code() as i32);
    }
    let underlying = error
        .userInfo()
        .objectForKey(underlying_key)
        .and_then(|object| object.downcast::<NSError>().ok());
    match underlying {
        Some(underlying) if &*underlying.domain() == posix => {
            io::Error::from_raw_os_error(underlying.code() as i32)
        }
        // NSFileReadNoPermissionError and NSFileWriteNoPermissionError, as the Trash reports a
        // folder it can't move.
        _ if matches!(error.code(), 257 | 513) => io::ErrorKind::PermissionDenied.into(),
        _ => io::Error::other(error.localizedDescription().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// A temp folder by its real path: `/var` is a link, and a delete refuses a path through
    /// one. Scan roots are canonical, so every item path is too.
    fn temp() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        (dir, root)
    }

    #[test]
    fn deletes_a_tree_without_following_symlinks() {
        let (_dir, root) = temp();
        let outside = root.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("kept"), b"kept").unwrap();
        let target = root.join("target");
        std::fs::create_dir_all(target.join("inner")).unwrap();
        std::fs::write(target.join("inner/file"), b"x").unwrap();
        std::os::unix::fs::symlink(&outside, target.join("link")).unwrap();

        delete(&target, &AtomicBool::new(false)).unwrap();
        assert!(!target.exists());
        assert!(outside.join("kept").exists());
    }

    #[test]
    fn a_read_only_folder_stops_its_own_delete_but_not_its_siblings() {
        let (_dir, root) = temp();
        let target = root.join("target");
        std::fs::create_dir_all(target.join("locked")).unwrap();
        std::fs::write(target.join("locked/file"), b"x").unwrap();
        std::fs::write(target.join("loose"), b"x").unwrap();
        std::fs::set_permissions(target.join("locked"), PermissionsExt::from_mode(0o555)).unwrap();

        let incomplete = delete(&target, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(incomplete.error.kind(), io::ErrorKind::PermissionDenied);
        assert!(incomplete.partial);
        assert!(!target.join("loose").exists());
        assert!(target.join("locked/file").exists());
        std::fs::set_permissions(target.join("locked"), PermissionsExt::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_tree_deeper_than_the_default_descriptor_limit_goes() {
        let (_dir, root) = temp();
        let target = root.join("deep");
        let mut deepest = target.clone();
        for _ in 0..400 {
            deepest.push("d");
        }
        std::fs::create_dir_all(&deepest).unwrap();
        std::fs::write(deepest.join("file"), b"x").unwrap();
        // launchd's default soft limit, which stops a walk near 250 levels.
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: room for one rlimit, then a valid one.
        unsafe {
            assert_eq!(libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit), 0);
            limit.rlim_cur = 256;
            assert_eq!(libc::setrlimit(libc::RLIMIT_NOFILE, &limit), 0);
        }
        delete(&target, &AtomicBool::new(false)).unwrap();
        assert!(!target.exists());
    }

    #[test]
    fn a_cancelled_delete_leaves_the_item() {
        let (_dir, root) = temp();
        std::fs::write(root.join("file"), b"x").unwrap();
        let incomplete = delete(&root.join("file"), &AtomicBool::new(true)).unwrap_err();
        assert_eq!(incomplete.error.kind(), io::ErrorKind::Interrupted);
        assert!(root.join("file").exists());
    }

    #[test]
    fn access_needs_write_on_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("file"), b"x").unwrap();
        assert_eq!(access(&locked), Access::Removable);
        std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o555)).unwrap();
        assert!(matches!(
            access(&locked.join("file")),
            Access::NeedsHelper(_)
        ));
        assert_eq!(access(&dir.path().join("missing")), Access::Gone);
        // A folder the user can't search hides the item, which still needs the helper.
        std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o000)).unwrap();
        assert!(matches!(
            access(&locked.join("file")),
            Access::NeedsHelper(_)
        ));
        std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o755)).unwrap();
    }
}
