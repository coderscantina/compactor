//! Checking a requested path: its spelling, the no-follow walk down to it and the refused list.
//!
//! A request path must be absolute and plain: no `.`, `..` or empty components. The helper
//! opens it from `/` one component at a time with `O_NOFOLLOW | O_DIRECTORY`, so a symlink
//! anywhere refuses the request. The refused list is checked twice: by spelling, ignoring ASCII
//! case, and by the device and inode of every directory the walk opened, which catches every
//! other spelling the file system accepts: firmlinks such as `/System/Volumes/Data/Users`,
//! Unicode case folding and normalization, hard links.

use std::collections::HashSet;
use std::ffi::{CStr, CString, OsStr};
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use compactor_helper::protocol::Failure;

/// A directory's or file's identity: device and inode.
pub type Identity = (u64, u64);

/// Trees nothing inside may go, and the one child each keeps open.
const TREES: &[(&str, Option<&str>)] = &[
    ("/System", None),
    ("/usr", Some("local")),
    ("/bin", None),
    ("/sbin", None),
    ("/private/var/db", None),
    ("/var/db", None),
    ("/private/var/audit", None),
    ("/var/audit", None),
    ("/private/var/at", None),
    ("/var/at", None),
    ("/private/var/vm", None),
    ("/var/vm", None),
    ("/private/var/root", None),
    ("/var/root", None),
    ("/Library/Apple", None),
    // What launchd, the login window and the security framework read as root.
    ("/Library/LaunchDaemons", None),
    ("/Library/LaunchAgents", None),
    ("/Library/PrivilegedHelperTools", None),
    ("/Library/Preferences", None),
    ("/Library/Keychains", None),
    ("/Library/Security", None),
    ("/Library/Extensions", None),
    ("/Library/SystemExtensions", None),
    ("/Library/StartupItems", None),
    ("/Library/Managed Preferences", None),
    ("/private/etc", None),
    ("/etc", None),
    ("/cores", None),
    ("/dev", None),
];

/// Paths that may not go themselves. Their contents may, unless a tree covers them.
const ITSELF: &[&str] = &[
    "/",
    "/Applications",
    "/Users",
    "/Users/Shared",
    "/Library",
    "/Library/Caches",
    "/Library/Application Support",
    "/private",
    "/Volumes",
    "/usr/local",
    "/private/var",
    "/var",
    "/private/var/folders",
    "/var/folders",
    "/private/tmp",
    "/tmp",
    "/opt",
];

/// The per-user temporary folders: `/private/var/folders/<xx>/<id>` and the level above each.
/// Their contents may go, the folders themselves not.
const TEMP_ROOT: &str = "/private/var/folders";

const DIR_FLAGS: i32 = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
/// An autofs trigger that mounts a volume when opened. Missing from the libc crate.
const DIR_MNTSTATUS_TRIGGER: u32 = 0x2;

pub fn refused() -> Failure {
    Failure::new(libc::EPERM, "Refused: a protected system location")
}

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

/// One protected tree.
struct Tree {
    spelling: Vec<Vec<u8>>,
    identity: Option<Identity>,
    /// The child that stays open, as `/usr/local` in `/usr`.
    except: Option<(Vec<u8>, Option<Identity>)>,
}

/// The refused list as it stands right now: the fixed entries, every user's home directory,
/// every mounted volume, the caller's bundle and the helper's own.
#[derive(Default)]
pub struct Protected {
    trees: Vec<Tree>,
    /// Spellings of paths that may not go themselves, each ancestor of a protected path
    /// included.
    itself: Vec<Vec<Vec<u8>>>,
    /// The identities of the same, and of every ancestor of a tree.
    identities: HashSet<Identity>,
}

impl Protected {
    /// The list for a request from the app at `caller`, its bundle.
    pub fn current(caller: Option<&Path>) -> Protected {
        let mut protected = Protected::default();
        for &(path, except) in TREES {
            protected.add_tree(Path::new(path), except);
        }
        for path in ITSELF {
            protected.add_itself(Path::new(path));
        }
        for home in homes() {
            protected.add_itself(&home);
        }
        for mount in mount_points() {
            protected.add_itself(&mount);
        }
        for temp in temp_folders() {
            protected.add_itself(&temp);
        }
        let own = std::env::current_exe().ok().and_then(|exe| bundle_of(&exe));
        for bundle in caller.into_iter().map(Path::to_path_buf).chain(own) {
            protected.add_tree(&bundle, None);
        }
        protected
    }

    fn add_tree(&mut self, path: &Path, except: Option<&str>) {
        let real = std::fs::canonicalize(path).ok();
        let identity = real.as_deref().and_then(stat);
        let except = except.map(|child| {
            (
                lower(child.as_bytes()),
                real.as_deref().and_then(|real| stat(&real.join(child))),
            )
        });
        for spelling in [Some(path), real.as_deref()].into_iter().flatten() {
            self.trees.push(Tree {
                spelling: spell(spelling),
                identity,
                except: except.clone(),
            });
            self.add_ancestors(spelling);
        }
    }

    fn add_itself(&mut self, path: &Path) {
        let real = std::fs::canonicalize(path).ok();
        for spelling in [Some(path), real.as_deref()].into_iter().flatten() {
            self.itself.push(spell(spelling));
            self.add_ancestors(spelling);
        }
        if let Some(identity) = real.as_deref().and_then(stat) {
            self.identities.insert(identity);
        }
    }

    /// Every ancestor of a protected path is protected itself.
    fn add_ancestors(&mut self, path: &Path) {
        for ancestor in path.ancestors().skip(1) {
            self.itself.push(spell(ancestor));
            if let Some(identity) = stat(ancestor) {
                self.identities.insert(identity);
            }
        }
    }

    /// Checks the spelling of a request path, before anything is opened.
    pub fn check_spelling(&self, parts: &[&OsStr]) -> Result<(), Failure> {
        let parts: Vec<Vec<u8>> = parts.iter().map(|part| lower(part.as_bytes())).collect();
        if self.itself.contains(&parts) {
            return Err(refused());
        }
        for tree in &self.trees {
            if !parts.starts_with(&tree.spelling) {
                continue;
            }
            let kept = tree.except.as_ref().is_some_and(|(child, _)| {
                parts.len() > tree.spelling.len() && parts[tree.spelling.len()] == *child
            });
            if !kept {
                return Err(refused());
            }
        }
        Ok(())
    }

    /// Checks the identities from `/` down to the target, the target last.
    pub fn check_chain(&self, chain: &[Identity]) -> Result<(), Failure> {
        if chain
            .last()
            .is_some_and(|target| self.identities.contains(target))
        {
            return Err(refused());
        }
        // The tree the walk is inside, if any.
        let mut inside: Option<&Tree> = None;
        for (index, identity) in chain.iter().enumerate() {
            if let Some(tree) = self
                .trees
                .iter()
                .find(|tree| tree.identity == Some(*identity))
            {
                inside = Some(tree);
                continue;
            }
            // Only the kept child right below the tree's own directory leaves it: the same
            // child reached through a firmlink below `/System` stays refused.
            if let Some(tree) = inside
                && let Some((_, Some(kept))) = &tree.except
                && kept == identity
                && index > 0
                && tree.identity == Some(chain[index - 1])
            {
                inside = None;
            }
        }
        match inside {
            Some(_) => Err(refused()),
            None => Ok(()),
        }
    }
}

fn spell(path: &Path) -> Vec<Vec<u8>> {
    path.as_os_str()
        .as_bytes()
        .split(|byte| *byte == b'/')
        .filter(|part| !part.is_empty())
        .map(lower)
        .collect()
}

fn lower(bytes: &[u8]) -> Vec<u8> {
    bytes.to_ascii_lowercase()
}

fn stat(path: &Path) -> Option<Identity> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path)
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()))
}

/// The `.app` that holds an executable at `Contents/MacOS/<name>`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension() == Some(OsStr::new("app"))).then(|| bundle.to_path_buf())
}

/// Every user's home directory: each one the directory services know, and each directory
/// right inside `/Users`.
fn homes() -> Vec<PathBuf> {
    // getpwent walks one shared cursor.
    static CURSOR: Mutex<()> = Mutex::new(());
    let mut homes = Vec::new();
    {
        let _cursor = CURSOR
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // SAFETY: the cursor is ours while the lock is held; each entry is copied before the
        // next call.
        unsafe {
            libc::setpwent();
            loop {
                let entry = libc::getpwent();
                if entry.is_null() {
                    break;
                }
                let dir = (*entry).pw_dir;
                if !dir.is_null() {
                    let dir = CStr::from_ptr(dir).to_bytes();
                    if dir.starts_with(b"/") {
                        homes.push(PathBuf::from(OsStr::from_bytes(dir)));
                    }
                }
            }
            libc::endpwent();
        }
    }
    if let Ok(users) = std::fs::read_dir("/Users") {
        homes.extend(users.flatten().map(|entry| entry.path()));
    }
    homes
}

/// The first two levels of directories in [`TEMP_ROOT`].
fn temp_folders() -> Vec<PathBuf> {
    let children = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .collect()
    };
    let first = children(Path::new(TEMP_ROOT));
    let second = first.iter().flat_map(|dir| children(dir));
    second.chain(first.iter().cloned()).collect()
}

/// The mount point of every mounted volume.
fn mount_points() -> Vec<PathBuf> {
    let mut list: *mut libc::statfs = std::ptr::null_mut();
    // SAFETY: getmntinfo points `list` at its own buffer, valid until the next call on this
    // thread; the names are copied right away.
    unsafe {
        let count = libc::getmntinfo(&mut list, libc::MNT_NOWAIT);
        (0..usize::try_from(count).unwrap_or(0))
            .map(|index| {
                let name = CStr::from_ptr((*list.add(index)).f_mntonname.as_ptr());
                PathBuf::from(OsStr::from_bytes(name.to_bytes()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(path: &str) -> Vec<&OsStr> {
        components(Path::new(path)).unwrap()
    }

    /// Spelling and identity checks together, as a delete runs them.
    fn check(protected: &Protected, path: &str) -> Result<(), Failure> {
        let parts = parts(path);
        protected.check_spelling(&parts)?;
        let Some((name, parents)) = parts.split_last() else {
            return Err(refused());
        };
        let walk = open_dirs(parents)?;
        let target = stat_at(&walk.dir, name).map_err(|error| Failure::os(&error))?;
        let mut chain = walk.chain;
        chain.push(target.identity);
        protected.check_chain(&chain)
    }

    #[test]
    fn relative_and_unplain_paths_are_rejected() {
        for path in [
            "", "tmp/a", "./a", "/a/../b", "/a/./b", "/a//b", "/a/", "/..", "/a/..",
        ] {
            let error = components(Path::new(path)).unwrap_err();
            assert_eq!(error.errno, libc::EINVAL, "{path}");
        }
        assert!(parts("/").is_empty());
        assert_eq!(parts("/a/b"), [OsStr::new("a"), OsStr::new("b")]);
    }

    #[test]
    fn every_refused_path_is_refused_in_every_spelling() {
        let protected = Protected::current(None);
        let home = std::env::var("HOME").unwrap();
        let user = home.rsplit('/').next().unwrap().to_owned();
        let mut paths: Vec<String> = [
            "/System",
            "/System/Library",
            "/System/Library/CoreServices",
            "/usr",
            "/usr/bin",
            "/usr/lib",
            "/usr/local",
            "/bin",
            "/bin/ls",
            "/sbin",
            "/sbin/launchd",
            "/private/var/db",
            "/private/var/db/dslocal",
            "/Library/Apple",
            "/private/etc",
            "/private/etc/hosts",
            "/cores",
            "/dev",
            "/dev/null",
            "/Applications",
            "/Users",
            "/Library",
            "/private",
            "/private/var",
            "/private/tmp",
            "/Volumes",
            "/private/var/root",
            "/private/var/root/Library",
            "/private/var/audit",
            "/private/var/at",
            "/private/var/at/tabs",
            "/private/var/vm",
            "/private/var/vm/sleepimage",
            "/private/var/folders",
            "/Library/LaunchDaemons",
            "/Library/LaunchAgents",
            "/Library/PrivilegedHelperTools",
            "/Library/Preferences",
            "/Library/Preferences/SystemConfiguration",
            "/Library/Keychains",
            "/Library/Keychains/System.keychain",
            "/Library/Security",
            "/Library/Extensions",
            "/Library/SystemExtensions",
            "/Library/StartupItems",
            "/Library/Managed Preferences",
            "/Library/Caches",
            "/Library/Application Support",
            // Firmlinks onto the data volume.
            "/System/Volumes/Data",
            "/System/Volumes/Data/Users",
            "/System/Volumes/Data/Library",
            "/System/Volumes/Data/private/var/db",
            "/System/Volumes/Data/usr/local",
            "/System/Volumes/Data/Applications",
            "/System/Volumes/Data/private/var/root",
            "/System/Volumes/Data/private/var/audit",
            "/System/Volumes/Data/private/var/at",
            "/System/Volumes/Data/private/var/vm",
            "/System/Volumes/Data/private/var/folders",
            "/System/Volumes/Data/Library/LaunchDaemons",
            "/System/Volumes/Data/Library/LaunchAgents",
            "/System/Volumes/Data/Library/PrivilegedHelperTools",
            "/System/Volumes/Data/Library/Preferences",
            "/System/Volumes/Data/Library/Keychains",
            "/System/Volumes/Data/Library/Security",
            "/System/Volumes/Data/Library/Extensions",
            "/System/Volumes/Data/Library/SystemExtensions",
            "/System/Volumes/Data/Library/Caches",
            "/System/Volumes/Data/Library/Application Support",
            "/System/Volumes/Data/Users/Shared",
            // Other cases.
            "/SYSTEM/Library",
            "/system/library",
            "/USR/bin",
            "/users",
            "/LIBRARY",
            "/library/apple",
            "/library/launchdaemons",
            "/LIBRARY/KEYCHAINS",
            "/Library/caches",
        ]
        .map(String::from)
        .to_vec();
        paths.push(home.clone());
        paths.push(format!("/USERS/{}", user.to_uppercase()));
        paths.push(format!("/System/Volumes/Data/Users/{user}"));
        paths.push("/Users/Shared".into());
        for path in &paths {
            if std::fs::symlink_metadata(path).is_err() {
                continue;
            }
            assert!(check(&protected, path).is_err(), "{path} was not refused");
        }
        // The per-user temporary folders, both levels.
        let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        let level2 = temp.parent().unwrap();
        for path in [level2, level2.parent().unwrap()] {
            let path = path.to_str().unwrap();
            assert!(path.starts_with("/private/var/folders/"), "{path}");
            assert!(check(&protected, path).is_err(), "{path} was not refused");
            let data = format!("/System/Volumes/Data{path}");
            assert!(check(&protected, &data).is_err(), "{data} was not refused");
        }
        // Symlinked spellings are refused by the walk: `/etc`, `/var` and `/tmp` are links.
        for path in [
            "/etc/hosts",
            "/var/db/dslocal",
            "/tmp/x",
            "/var/root",
            "/var/audit",
            "/var/at/tabs",
            "/var/vm/sleepimage",
            "/var/folders",
        ] {
            assert!(check(&protected, path).is_err(), "{path} was not refused");
        }
        // And by spelling, before anything is opened: each tree and what is inside it.
        for path in [
            "/var/root",
            "/var/root/x",
            "/var/audit/x",
            "/var/at/x",
            "/var/vm/x",
            "/var/folders",
            "/Library/LaunchDaemons/x.plist",
            "/Library/LaunchAgents/x.plist",
            "/Library/PrivilegedHelperTools/x",
            "/Library/Preferences/x.plist",
            "/Library/Keychains/x",
            "/Library/Security/x",
            "/Library/Extensions/x.kext",
            "/Library/SystemExtensions/x",
            "/Library/StartupItems/x",
            "/Library/Managed Preferences/x",
            "/cores/core.1",
            "/Library/Caches",
            "/Library/Application Support",
            "/Users/Shared",
        ] {
            let error = protected.check_spelling(&parts(path));
            assert!(error.is_err(), "{path} was not refused by spelling");
        }
        // `/` and `/etc` themselves.
        assert!(protected.check_spelling(&parts("/etc")).is_err());
        assert!(check(&protected, "/").is_err());
    }

    #[test]
    fn a_unicode_case_variant_cant_reach_a_tree() {
        // U+017F LATIN SMALL LETTER LONG S folds to "s" on a case-insensitive volume. The
        // spelling check doesn't know that; the identity check does.
        let protected = Protected::current(None);
        let path = "/\u{17F}ystem/Library";
        assert!(protected.check_spelling(&parts(path)).is_ok());
        assert!(check(&protected, path).is_err());
    }

    #[test]
    fn ancestors_of_protected_paths_and_the_callers_bundle_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let bundle = root.join("apps/Compactor.app");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        std::fs::write(root.join("apps/other"), b"x").unwrap();
        let protected = Protected::current(Some(&bundle));
        for path in [&bundle, &bundle.join("Contents"), &root.join("apps"), &root] {
            assert!(
                check(&protected, path.to_str().unwrap()).is_err(),
                "{path:?}"
            );
        }
        assert!(check(&protected, root.join("apps/other").to_str().unwrap()).is_ok());
    }

    #[test]
    fn ordinary_paths_pass() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        let protected = Protected::current(None);
        assert!(check(&protected, root.join("a/b").to_str().unwrap()).is_ok());
        assert!(check(&protected, root.join("a").to_str().unwrap()).is_ok());
        // What is inside an "itself" entry may go: the temp folder holds `root`, and a cache.
        for path in [
            "/Library/Caches/x",
            "/Library/Application Support/x",
            "/Users/Shared/x",
        ] {
            assert!(protected.check_spelling(&parts(path)).is_ok(), "{path}");
        }
        // Inside `/usr/local` is the one open part of `/usr`.
        if let Ok(entries) = std::fs::read_dir("/usr/local") {
            for entry in entries.flatten().take(3) {
                let path = entry.path();
                if std::fs::symlink_metadata(&path).is_ok() {
                    assert!(
                        check(&protected, path.to_str().unwrap()).is_ok(),
                        "{path:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_symlink_anywhere_in_the_path_refuses_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        std::fs::create_dir_all(root.join("real/inner")).unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        let path = root.join("link/inner");
        let parts = components(&path).unwrap();
        let error = open_dirs(&parts).err().unwrap();
        assert_eq!(error.errno, libc::ELOOP);
    }

    #[test]
    fn a_mount_point_is_recognised() {
        let data = open_dirs(&parts("/System/Volumes/Data")).unwrap();
        assert!(is_mount_point(std::os::fd::AsFd::as_fd(&data.dir)).unwrap());
        let users = open_dirs(&parts("/Users")).unwrap();
        assert!(!is_mount_point(std::os::fd::AsFd::as_fd(&users.dir)).unwrap());
    }
}
