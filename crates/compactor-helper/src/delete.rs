//! The delete request: removes each path for good, never following a symlink and never leaving
//! the volume the path is on.
//!
//! The parent is reached with no-follow opens from `/`, the target is checked against the
//! refused list by spelling and by identity, and everything is removed with
//! `compactor_helper::walk`, relative to open directory descriptors.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use compactor_helper::protocol::Failure;
use compactor_helper::walk;

use crate::paths::{self, Protected};

/// Removes `path` for good, or says why not.
pub fn delete(path: &Path, protected: &Protected) -> Result<(), Failure> {
    let parts = walk::components(path)?;
    protected.check_spelling(&parts)?;
    let Some((name, parents)) = parts.split_last() else {
        return Err(paths::refused());
    };
    let dirs = walk::open_dirs(parents)?;
    let target = walk::stat_at(&dirs.dir, name).map_err(|error| Failure::os(&error))?;
    let mut chain = dirs.chain;
    let parent = *chain.last().expect("the walk opens / at least");
    chain.push(target.identity);
    protected.check_chain(&chain)?;
    if !target.is_dir {
        return walk::unlink(&dirs.dir, name, 0);
    }
    if target.identity.0 != parent.0 {
        return Err(walk::another_volume());
    }
    walk::remove_dir(&dirs.dir, name, target.identity, &AtomicBool::new(false)).result()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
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
