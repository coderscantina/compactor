//! Trees from a literal description, for tests without a disk.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::attr::Meta;
use crate::source::RawEntry;
use crate::tree::{EntryId, Kind, Tree};
use crate::volume::Volume;

const DEV: u64 = 1;

/// Builds a [`Tree`] in memory. Paths are relative to the root and create missing parent
/// directories, which have no allocation of their own.
///
/// ```
/// use compactor_scan::{SizeMode, TreeBuilder};
///
/// let tree = TreeBuilder::new("/Volumes/Test")
///     .file("Projects/app/target/debug/app", 8192, 8000)
///     .file("Projects/app/Cargo.toml", 4096, 120)
///     .symlink("Projects/latest", 10)
///     .blocked("Library/Private")
///     .build();
/// assert_eq!(tree.totals().get(SizeMode::Disk), 12288);
/// assert_eq!(tree.blocked_count(), 1);
/// ```
pub struct TreeBuilder {
    tree: Tree,
    next_ino: u64,
}

impl TreeBuilder {
    pub fn new(root: impl AsRef<OsStr>) -> TreeBuilder {
        TreeBuilder {
            tree: Tree::new(root.as_ref(), DEV, None),
            next_ino: 1 << 32,
        }
    }

    /// Sets the volume figures. With `mount_point` equal to the root, the tree reports "Not
    /// accounted for".
    pub fn volume(mut self, volume: Volume) -> Self {
        let root = self.tree.entry(self.tree.root()).expect("the root").name();
        let volume_root = Path::new(root) == volume.mount_point;
        self.tree.set_volume(Some(volume), volume_root);
        self
    }

    pub fn file(self, path: impl AsRef<Path>, disk: u64, logical: u64) -> Self {
        self.leaf(path.as_ref(), Kind::File, disk, logical, 1, None)
    }

    pub fn symlink(self, path: impl AsRef<Path>, logical: u64) -> Self {
        self.leaf(path.as_ref(), Kind::Symlink, 0, logical, 1, None)
    }

    /// One path of a hard-linked file. Paths with the same `file` share one file, counted at the
    /// first path added.
    pub fn hard_link(self, path: impl AsRef<Path>, disk: u64, logical: u64, file: u64) -> Self {
        self.leaf(path.as_ref(), Kind::File, disk, logical, 2, Some(file))
    }

    /// A path of the hard-linked file `file`, which has `links` paths in all, in the scan or not.
    pub fn links(
        self,
        path: impl AsRef<Path>,
        disk: u64,
        logical: u64,
        file: u64,
        links: u64,
    ) -> Self {
        self.leaf(path.as_ref(), Kind::File, disk, logical, links, Some(file))
    }

    /// A file last modified at `modified`. Directories created for it take that time too, as the
    /// newest below them.
    pub fn dated_file(
        mut self,
        path: impl AsRef<Path>,
        disk: u64,
        logical: u64,
        modified: SystemTime,
    ) -> Self {
        let secs = modified.duration_since(UNIX_EPOCH).map_or(0, |since| {
            u32::try_from(since.as_secs()).unwrap_or(u32::MAX)
        });
        self.leaf_meta(path.as_ref(), disk, logical, secs, None);
        self
    }

    /// One path of a set of full APFS clones. Paths with the same `clone` share their blocks,
    /// counted at the first path added.
    pub fn clone_file(
        mut self,
        path: impl AsRef<Path>,
        disk: u64,
        logical: u64,
        clone: u64,
    ) -> Self {
        self.leaf_meta(path.as_ref(), disk, logical, 0, Some(clone));
        self
    }

    /// An empty directory.
    pub fn dir(mut self, path: impl AsRef<Path>) -> Self {
        self.dir_at(path.as_ref());
        self
    }

    /// A directory that couldn't be read.
    pub fn blocked(mut self, path: impl AsRef<Path>) -> Self {
        let id = self.dir_at(path.as_ref());
        self.tree.mark_blocked(id);
        self
    }

    /// A mount point of another volume.
    pub fn other_volume(mut self, path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        let parent = self.parent_of(path);
        let raw = self.raw(path, Kind::Directory, 0, 0, 1, None);
        self.tree.insert(
            parent,
            &RawEntry {
                dev: DEV + 1,
                ..raw
            },
        );
        self
    }

    pub fn build(self) -> Tree {
        self.tree
    }

    fn leaf(
        mut self,
        path: &Path,
        kind: Kind,
        disk: u64,
        logical: u64,
        nlink: u64,
        ino: Option<u64>,
    ) -> Self {
        let parent = self.parent_of(path);
        let raw = self.raw(path, kind, disk, logical, nlink, ino);
        self.tree.insert(parent, &raw);
        self
    }

    fn leaf_meta(
        &mut self,
        path: &Path,
        disk: u64,
        logical: u64,
        modified: u32,
        clone: Option<u64>,
    ) {
        let parent = self.parent_of(path);
        let raw = self.raw(path, Kind::File, disk, logical, 1, None);
        let meta = Meta {
            modified,
            clone,
            ..raw.meta()
        };
        self.tree.insert_meta(parent, raw.name.as_bytes(), &meta);
    }

    fn raw(
        &mut self,
        path: &Path,
        kind: Kind,
        disk: u64,
        logical: u64,
        nlink: u64,
        ino: Option<u64>,
    ) -> RawEntry {
        self.next_ino += 1;
        RawEntry {
            name: path.file_name().expect("a path names an entry").to_owned(),
            kind,
            disk,
            logical,
            nlink,
            ino: ino.unwrap_or(self.next_ino),
            dev: DEV,
        }
    }

    fn parent_of(&mut self, path: &Path) -> EntryId {
        match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => self.dir_at(parent),
            _ => self.tree.root(),
        }
    }

    /// The directory at `path`, created with its parents if missing.
    fn dir_at(&mut self, path: &Path) -> EntryId {
        let mut id = self.tree.root();
        for part in path.iter() {
            let existing = self
                .tree
                .children(id)
                .find(|child| self.tree.entry(*child).is_some_and(|e| e.name() == part));
            id = match existing {
                Some(child) => child,
                None => {
                    let raw = self.raw(Path::new(part), Kind::Directory, 0, 0, 1, None);
                    self.tree.insert(id, &raw).expect("the parent is live")
                }
            };
        }
        id
    }
}
