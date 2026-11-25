//! The delete request: removes each path for good, never following a symlink and never leaving
//! the volume the path is on.
//!
//! The parent is reached with no-follow opens from `/`, the target is checked against the
//! refused list by spelling and by identity, and everything is removed with `unlinkat`
//! relative to open directory descriptors. A directory is walked with no-follow opens; each
//! child directory must have the device and inode the listing reported and the device of the
//! target, and must not be a mount point, or it is left alone. A symlink is removed as a link.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::path::Path;

use compactor_helper::protocol::Failure;
use compactor_scan::Kind;

use crate::paths::{self, Identity, Protected};

/// Removes `path` for good, or says why not.
pub fn delete(path: &Path, protected: &Protected) -> Result<(), Failure> {
    let parts = paths::components(path)?;
    protected.check_spelling(&parts)?;
    let Some((name, parents)) = parts.split_last() else {
        return Err(paths::refused());
    };
    let walk = paths::open_dirs(parents)?;
    let target = paths::stat_at(&walk.dir, name).map_err(|error| Failure::os(&error))?;
    let mut chain = walk.chain;
    let parent = *chain.last().expect("the walk opens / at least");
    chain.push(target.identity);
    protected.check_chain(&chain)?;
    if !target.is_dir {
        return unlink(&walk.dir, name, 0);
    }
    if target.identity.0 != parent.0 {
        return Err(another_volume());
    }
    remove_dir(&walk.dir, name, target.identity)
}

fn another_volume() -> Failure {
    Failure::new(libc::EXDEV, "Refused: another volume is mounted there")
}

/// Removes the directory `name` in `parent`, which must still be `expected`, and everything in
/// it that is on its volume. Goes on past failures and reports the first.
pub fn remove_dir(parent: &OwnedFd, name: &OsStr, expected: Identity) -> Result<(), Failure> {
    let root = open_child(parent, name, expected, expected.0)?;
    let dev = expected.0;
    let mut first: Option<Failure> = None;
    let mut fail = |failure: Failure| {
        first.get_or_insert(failure);
    };
    // Each level: an open directory, the entries left to remove and its name in the level
    // above. The heap holds the depth, not the stack.
    let mut levels = vec![Level::open(root, None)?];
    while let Some(level) = levels.last_mut() {
        let Some(entry) = level.entries.pop() else {
            let done = levels.pop().expect("a level is open");
            if let (Some(name), Some(above)) = (done.name, levels.last()) {
                drop(done.dir);
                if let Err(failure) = unlink(&above.dir, &name, libc::AT_REMOVEDIR) {
                    fail(failure);
                }
            }
            continue;
        };
        if entry.kind != Kind::Directory {
            if let Err(failure) = unlink(&level.dir, &entry.name, 0) {
                fail(failure);
            }
            continue;
        }
        let child = open_child(&level.dir, &entry.name, (entry.dev, entry.ino), dev)
            .and_then(|child| Level::open(child, Some(entry.name)));
        match child {
            Ok(child) => levels.push(child),
            Err(failure) => fail(failure),
        }
    }
    if let Some(failure) = first {
        return Err(failure);
    }
    unlink(parent, name, libc::AT_REMOVEDIR)
}

struct Level {
    dir: OwnedFd,
    entries: Vec<compactor_scan::RawEntry>,
    name: Option<OsString>,
}

impl Level {
    fn open(dir: OwnedFd, name: Option<OsString>) -> Result<Level, Failure> {
        let entries =
            compactor_scan::read_dir_at(dir.as_fd()).map_err(|error| Failure::os(&error))?;
        Ok(Level { dir, entries, name })
    }
}

/// Opens a child directory without following a link and checks it is still the directory
/// that was listed, on the volume `dev`, and not a mount point.
fn open_child(
    dir: &OwnedFd,
    name: &OsStr,
    expected: Identity,
    dev: u64,
) -> Result<OwnedFd, Failure> {
    let child = paths::open_at(Some(dir), name).map_err(|error| match error.raw_os_error() {
        Some(libc::ELOOP) | Some(libc::ENOTDIR) => Failure::new(
            libc::ELOOP,
            "Refused: a folder was replaced by a link while deleting",
        ),
        _ => Failure::os(&error),
    })?;
    // A listing reports a mount point with the identity of the folder below it, so the volume
    // is checked first.
    let identity = paths::identity(&child).map_err(|error| Failure::os(&error))?;
    if identity.0 != dev || paths::is_mount_point(child.as_fd()).unwrap_or(true) {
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

fn unlink(dir: &OwnedFd, name: &OsStr, flags: i32) -> Result<(), Failure> {
    let c_name = paths::c_name(name).map_err(|error| Failure::os(&error))?;
    // SAFETY: an open directory and a NUL-terminated name. unlinkat never follows a link in
    // the last component.
    if unsafe { libc::unlinkat(dir.as_raw_fd(), c_name.as_ptr(), flags) } == 0 {
        Ok(())
    } else {
        Err(Failure::os(&io::Error::last_os_error()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        Fixture { _dir: dir, root }
    }

    fn tree(root: &Path) {
        fs::create_dir_all(root.join("a/b/c")).unwrap();
        fs::write(root.join("a/file"), b"one").unwrap();
        fs::write(root.join("a/b/c/deep"), b"two").unwrap();
        std::os::unix::fs::symlink("file", root.join("a/b/link")).unwrap();
    }

    fn none() -> Protected {
        Protected::current(None)
    }

    #[test]
    fn a_tree_and_a_file_are_removed() {
        let f = fixture();
        tree(&f.root);
        fs::write(f.root.join("single"), b"x").unwrap();
        delete(&f.root.join("single"), &none()).unwrap();
        delete(&f.root.join("a"), &none()).unwrap();
        assert_eq!(fs::read_dir(&f.root).unwrap().count(), 0);
    }

    #[test]
    fn a_symlink_is_removed_as_a_link() {
        let f = fixture();
        fs::create_dir(f.root.join("keep")).unwrap();
        fs::write(f.root.join("keep/precious"), b"x").unwrap();
        std::os::unix::fs::symlink(f.root.join("keep"), f.root.join("to-dir")).unwrap();
        std::os::unix::fs::symlink(f.root.join("keep/precious"), f.root.join("to-file")).unwrap();
        // A link inside a folder that goes: the link goes, its target stays.
        fs::create_dir(f.root.join("doomed")).unwrap();
        std::os::unix::fs::symlink(f.root.join("keep"), f.root.join("doomed/inside")).unwrap();
        for name in ["to-dir", "to-file", "doomed"] {
            delete(&f.root.join(name), &none()).unwrap();
            assert!(fs::symlink_metadata(f.root.join(name)).is_err());
        }
        assert_eq!(fs::read(f.root.join("keep/precious")).unwrap(), b"x");
    }

    #[test]
    fn a_symlink_in_the_parent_path_refuses_the_delete() {
        let f = fixture();
        tree(&f.root);
        std::os::unix::fs::symlink(f.root.join("a"), f.root.join("via")).unwrap();
        let error = delete(&f.root.join("via/b"), &none()).unwrap_err();
        assert_eq!(error.errno, libc::ELOOP);
        assert!(f.root.join("a/b/c/deep").exists());
    }

    #[test]
    fn a_folder_swapped_for_a_link_during_the_walk_is_not_followed() {
        let f = fixture();
        tree(&f.root);
        fs::create_dir(f.root.join("outside")).unwrap();
        fs::write(f.root.join("outside/precious"), b"x").unwrap();
        // List `a`, then swap `a/b` for a link to `outside` before the walk opens it, as a race
        // would. `open_child` must refuse what the listing called a folder.
        let walk = paths::open_dirs(&paths::components(&f.root).unwrap()).unwrap();
        let a = paths::stat_at(&walk.dir, OsStr::new("a")).unwrap();
        let dir = paths::open_at(Some(&walk.dir), OsStr::new("a")).unwrap();
        let listed = compactor_scan::read_dir_at(dir.as_fd()).unwrap();
        let b = listed.iter().find(|entry| entry.name == "b").unwrap();
        fs::rename(f.root.join("a/b"), f.root.join("moved")).unwrap();
        std::os::unix::fs::symlink(f.root.join("outside"), f.root.join("a/b")).unwrap();
        let error = open_child(&dir, OsStr::new("b"), (b.dev, b.ino), a.identity.0).unwrap_err();
        assert_eq!(error.errno, libc::ELOOP);
        // A different folder in its place is refused too.
        fs::remove_file(f.root.join("a/b")).unwrap();
        fs::create_dir(f.root.join("a/b")).unwrap();
        let error = open_child(&dir, OsStr::new("b"), (b.dev, b.ino), a.identity.0).unwrap_err();
        assert_eq!(error.errno, libc::EAGAIN);
        // The whole delete of `a` removes the new `b` and leaves `outside` alone.
        delete(&f.root.join("a"), &none()).unwrap();
        assert_eq!(fs::read(f.root.join("outside/precious")).unwrap(), b"x");
    }

    #[test]
    fn relative_and_dotted_paths_are_rejected() {
        let f = fixture();
        tree(&f.root);
        for path in [
            PathBuf::from("a"),
            f.root.join("a/../a"),
            f.root.join("a/./b"),
            PathBuf::from(format!("{}//a", f.root.display())),
        ] {
            assert_eq!(
                delete(&path, &none()).unwrap_err().errno,
                libc::EINVAL,
                "{path:?}"
            );
        }
        assert!(f.root.join("a/b/c/deep").exists());
    }

    #[test]
    fn refused_paths_stay() {
        let protected = none();
        for path in [
            "/",
            "/System",
            "/usr/bin",
            "/private/etc/hosts",
            "/Users",
            "/Library",
        ] {
            let error = delete(Path::new(path), &protected).unwrap_err();
            assert_eq!(error.errno, libc::EPERM, "{path}");
        }
        // Firmlinked onto the data volume.
        let home = std::env::var("HOME").unwrap();
        let error = delete(
            &Path::new("/System/Volumes/Data").join(&home[1..]),
            &protected,
        );
        assert_eq!(error.unwrap_err().errno, libc::EPERM);
        assert_eq!(
            delete(Path::new(&home), &protected).unwrap_err().errno,
            libc::EPERM
        );
    }

    /// A disk image attached below a temp directory, detached on drop.
    struct Mounted(PathBuf);

    impl Drop for Mounted {
        fn drop(&mut self) {
            let _ = std::process::Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(&self.0)
                .output();
        }
    }

    fn hdiutil(args: &[&OsStr]) {
        let output = std::process::Command::new("hdiutil")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "hdiutil {args:?}: {output:?}");
    }

    #[test]
    fn a_delete_never_crosses_into_a_mounted_volume() {
        let f = fixture();
        let image = f.root.join("volume.dmg");
        let mount = f.root.join("tree/mnt");
        fs::create_dir_all(&mount).unwrap();
        fs::write(f.root.join("tree/beside"), b"x").unwrap();
        hdiutil(&[
            "create".as_ref(),
            "-size".as_ref(),
            "8m".as_ref(),
            "-fs".as_ref(),
            "APFS".as_ref(),
            "-volname".as_ref(),
            "CompactorHelperTest".as_ref(),
            "-layout".as_ref(),
            "NONE".as_ref(),
            image.as_os_str(),
        ]);
        hdiutil(&[
            "attach".as_ref(),
            "-nobrowse".as_ref(),
            "-noautoopen".as_ref(),
            "-mountpoint".as_ref(),
            mount.as_os_str(),
            image.as_os_str(),
        ]);
        let _mounted = Mounted(mount.clone());
        fs::write(mount.join("inside"), b"keep").unwrap();

        // The mount point and every folder above it are refused up front.
        let protected = none();
        for path in [&mount, &f.root.join("tree")] {
            assert_eq!(
                delete(path, &protected).unwrap_err().errno,
                libc::EPERM,
                "{path:?}"
            );
        }
        // A volume mounted after the list was made: the walk stops at it and reports it.
        let stale = Protected::default();
        let error = delete(&f.root.join("tree"), &stale).unwrap_err();
        assert_eq!(error.errno, libc::EXDEV);
        assert_eq!(fs::read(mount.join("inside")).unwrap(), b"keep");
        assert!(!f.root.join("tree/beside").exists());
        // The mount point itself, by device.
        assert_eq!(delete(&mount, &stale).unwrap_err().errno, libc::EXDEV);
        assert_eq!(fs::read(mount.join("inside")).unwrap(), b"keep");
    }
}
