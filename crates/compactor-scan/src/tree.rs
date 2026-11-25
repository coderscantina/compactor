//! The entry tree: a compact arena of entries with sizes kept consistent on every change.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::num::NonZeroU16;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Arc;

use crate::attr::{Listing, Meta};
use crate::rules::RuleSet;
use crate::source::RawEntry;
use crate::volume::Volume;

/// A handle to one entry of a [`Tree`]. Ids of removed entries are never reused, so a stale id
/// resolves to `None` instead of to another entry. The root keeps its id for the life of the tree.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct EntryId {
    /// The node's place in the arena.
    index: u32,
    /// The arena generation the id was handed out in. A root rescan empties the arena and starts
    /// the next one, so the ids of the old entries stop resolving. Zero for the root.
    generation: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    File,
    Directory,
    Symlink,
    /// Sockets, pipes, devices.
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Ok,
    /// A directory that couldn't be read. It has no size and no children.
    Blocked,
    /// A mount point below the root. It has no size and no children.
    OtherVolume,
    /// A hard link whose file is counted at another path. Its sizes are zero.
    Linked,
}

/// Which of the two sizes a view shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SizeMode {
    /// Allocated blocks, what a delete frees. The default everywhere.
    #[default]
    Disk,
    /// Byte length.
    Logical,
}

/// The id of a reclaimable rule that matched an entry, see [`RuleSet`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RuleId(pub NonZeroU16);

/// Both sizes of an entry. A directory's are the sums of everything below it plus its own
/// allocation. Its own logical size counts as zero.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Sizes {
    pub disk: u64,
    pub logical: u64,
}

impl Sizes {
    pub fn get(self, mode: SizeMode) -> u64 {
        match mode {
            SizeMode::Disk => self.disk,
            SizeMode::Logical => self.logical,
        }
    }

    fn add(&mut self, other: Sizes) {
        self.disk += other.disk;
        self.logical += other.logical;
    }

    fn sub(&mut self, other: Sizes) {
        self.disk -= other.disk;
        self.logical -= other.logical;
    }
}

const NONE: u32 = u32::MAX;

/// 48 bytes. The name lives in the tree's shared name buffer.
struct Node {
    name_start: u32,
    name_len: u16,
    kind: Kind,
    state: State,
    rule: Option<RuleId>,
    removed: bool,
    parent: u32,
    first_child: u32,
    next_sibling: u32,
    /// Entries below this one.
    items: u32,
    sizes: Sizes,
}

/// Identifies a file by device and inode, for hard link accounting.
type FileKey = (u64, u64);

/// The paths of one hard-linked file. `counted` carries the sizes, the others are [`State::Linked`].
struct LinkGroup {
    counted: EntryId,
    sizes: Sizes,
    others: Vec<EntryId>,
}

/// The result of a scan. Read it through [`crate::Scan::read`] while a scan runs.
///
/// After every change, each directory's sizes equal its own allocation plus the sums of its
/// children, and its item count equals the number of entries below it.
pub struct Tree {
    nodes: Vec<Node>,
    names: Vec<u8>,
    links: HashMap<FileKey, LinkGroup>,
    link_keys: HashMap<EntryId, FileKey>,
    blocked: u64,
    root_dev: u64,
    volume: Option<Volume>,
    /// The root is the volume's mount point, symlinks resolved.
    volume_root: bool,
    /// The generation of the ids handed out since the last root rescan.
    generation: u32,
    /// Entries tagged with a rule, in insertion order. Removed ones are skipped on reading and
    /// dropped when a job ends.
    matched: Vec<EntryId>,
    /// The rules of the latest job, for the labels of the tags.
    rules: Option<Arc<RuleSet>>,
}

/// A read-only view of one entry.
#[derive(Clone, Copy)]
pub struct Entry<'a> {
    tree: &'a Tree,
    id: EntryId,
}

impl<'a> Entry<'a> {
    fn node(&self) -> &'a Node {
        &self.tree.nodes[self.id.index as usize]
    }

    pub fn id(&self) -> EntryId {
        self.id
    }

    /// The file name. For the root, the full root path.
    pub fn name(&self) -> &'a OsStr {
        let node = self.node();
        let start = node.name_start as usize;
        OsStr::from_bytes(&self.tree.names[start..start + node.name_len as usize])
    }

    pub fn kind(&self) -> Kind {
        self.node().kind
    }

    pub fn state(&self) -> State {
        self.node().state
    }

    pub fn sizes(&self) -> Sizes {
        self.node().sizes
    }

    pub fn size(&self, mode: SizeMode) -> u64 {
        self.node().sizes.get(mode)
    }

    /// The number of entries below this one, at any depth. Zero for anything but a directory.
    pub fn items(&self) -> u64 {
        self.node().items.into()
    }

    /// The reclaimable rule that tags this directory.
    pub fn rule(&self) -> Option<RuleId> {
        self.node().rule
    }

    /// The label of the rule that tags this directory, from the rules of the latest job.
    pub fn rule_label(&self) -> Option<&'a str> {
        self.tree.rules.as_deref()?.label(self.node().rule?)
    }

    /// `None` for the root.
    pub fn parent(&self) -> Option<EntryId> {
        let parent = self.node().parent;
        (parent != NONE).then_some(self.tree.id_at(parent))
    }
}

impl Tree {
    /// A tree holding only its root directory, named by the full root path.
    pub(crate) fn new(root: &OsStr, root_dev: u64, volume: Option<Volume>) -> Tree {
        let mut tree = Tree {
            nodes: Vec::new(),
            names: Vec::new(),
            links: HashMap::new(),
            link_keys: HashMap::new(),
            blocked: 0,
            root_dev,
            volume,
            volume_root: false,
            generation: 1,
            matched: Vec::new(),
            rules: None,
        };
        tree.push_node(root.as_bytes(), Kind::Directory, State::Ok, NONE);
        tree
    }

    pub fn root(&self) -> EntryId {
        self.id_at(0)
    }

    /// The entry, or `None` once it was removed.
    pub fn entry(&self, id: EntryId) -> Option<Entry<'_>> {
        if id != self.id_at(id.index) {
            return None;
        }
        let node = self.nodes.get(id.index as usize)?;
        (!node.removed).then_some(Entry { tree: self, id })
    }

    /// The id of the node at `index` in the current generation.
    fn id_at(&self, index: u32) -> EntryId {
        EntryId {
            index,
            generation: if index == 0 { 0 } else { self.generation },
        }
    }

    /// The root's sizes, the scan's totals.
    pub fn totals(&self) -> Sizes {
        self.nodes[0].sizes
    }

    /// Directories marked [`State::Blocked`].
    pub fn blocked_count(&self) -> u64 {
        self.blocked
    }

    /// The device the scan stays on.
    pub fn root_dev(&self) -> u64 {
        self.root_dev
    }

    /// The figures of the root's volume, read when the root was last scanned.
    pub fn volume(&self) -> Option<&Volume> {
        self.volume.as_ref()
    }

    /// The space the scan can't account for: the volume's used space minus the scan's total on
    /// disk. `Some` only when the root is the volume's mount point and the difference is more
    /// than 1% of used space.
    pub fn not_accounted_for(&self) -> Option<u64> {
        let volume = self.volume.as_ref().filter(|_| self.volume_root)?;
        let missing = volume.used.checked_sub(self.totals().disk)?;
        (missing > volume.used / 100).then_some(missing)
    }

    /// The children of a directory, unsorted.
    pub fn children(&self, id: EntryId) -> impl Iterator<Item = EntryId> + '_ {
        let first = self
            .entry(id)
            .map_or(NONE, |entry| entry.node().first_child);
        std::iter::successors((first != NONE).then_some(self.id_at(first)), |child| {
            let next = self.nodes[child.index as usize].next_sibling;
            (next != NONE).then_some(self.id_at(next))
        })
    }

    /// The children of a directory, largest first in the given mode, ties by name.
    pub fn children_by_size(&self, id: EntryId, mode: SizeMode) -> Vec<EntryId> {
        let mut children: Vec<EntryId> = self.children(id).collect();
        children.sort_by(|a, b| {
            let (a, b) = (Entry { tree: self, id: *a }, Entry { tree: self, id: *b });
            b.size(mode)
                .cmp(&a.size(mode))
                .then_with(|| a.name().cmp(b.name()))
        });
        children
    }

    /// The full path of an entry, or `None` once it was removed.
    pub fn path(&self, id: EntryId) -> Option<PathBuf> {
        let mut parts = Vec::new();
        let mut entry = self.entry(id)?;
        loop {
            parts.push(entry.name());
            match entry.parent() {
                Some(parent) => {
                    entry = Entry {
                        tree: self,
                        id: parent,
                    }
                }
                None => break,
            }
        }
        Some(parts.iter().rev().collect())
    }

    /// Every entry tagged with a reclaimable rule, unsorted. No two of them are nested: the scan
    /// doesn't look for matches inside a match.
    pub fn reclaimable(&self) -> impl Iterator<Item = EntryId> + '_ {
        self.matched
            .iter()
            .copied()
            .filter(|id| self.entry(*id).is_some())
    }

    /// The sum of the reclaimable entries' sizes: what deleting all of them frees.
    pub fn reclaimable_total(&self) -> Sizes {
        let mut total = Sizes::default();
        for id in self.reclaimable() {
            total.add(self.nodes[id.index as usize].sizes);
        }
        total
    }

    /// The rules of the latest scan or rescan, which name the tags. `None` when it ran without.
    pub fn rules(&self) -> Option<&RuleSet> {
        self.rules.as_deref()
    }

    /// Whether the entry or one of its ancestors is tagged with a rule.
    pub(crate) fn in_match(&self, id: EntryId) -> bool {
        let mut index = id.index;
        while index != NONE {
            let node = &self.nodes[index as usize];
            if node.rule.is_some() {
                return true;
            }
            index = node.parent;
        }
        false
    }

    pub(crate) fn set_rules(&mut self, rules: Option<Arc<RuleSet>>) {
        self.rules = rules;
    }

    /// Removes an entry and everything below it after a delete, and updates every ancestor. A
    /// hard-linked file counted here moves its sizes to one of its remaining paths. Returns
    /// `false` for the root and for removed entries.
    pub fn remove(&mut self, id: EntryId) -> bool {
        if id == self.root() || self.entry(id).is_none() {
            return false;
        }
        self.unlink(id);
        self.drop_subtree(id);
        true
    }

    /// Adds an entry below `parent` and adds its sizes to every ancestor. Directories start with
    /// their own allocation and grow as their children are inserted. Returns `None` when the
    /// parent was removed in the meantime.
    pub(crate) fn insert(&mut self, parent: EntryId, raw: &RawEntry) -> Option<EntryId> {
        self.entry(parent)?;
        Some(self.attach(parent, raw.name.as_bytes(), &raw.meta()))
    }

    /// Adds one directory listing below `parent` and records in `walk` the entries to descend
    /// into, with their index in the listing. Returns `false` when the parent was removed.
    pub(crate) fn insert_listing(
        &mut self,
        parent: EntryId,
        listing: &Listing,
        walk: &mut Vec<(EntryId, usize)>,
    ) -> bool {
        if self.entry(parent).is_none() {
            return false;
        }
        self.nodes.reserve(listing.len());
        for (index, (name, meta)) in listing.iter().enumerate() {
            let id = self.attach(parent, name, meta);
            let node = &self.nodes[id.index as usize];
            if node.kind == Kind::Directory && node.state == State::Ok {
                walk.push((id, index));
            }
        }
        true
    }

    /// Re-reads an entry in place from `meta`, keeping its id: drops its children and resets it to
    /// its own sizes. Returns whether it is a directory to walk again. The root always is, any
    /// other mount point is not.
    pub(crate) fn reset(&mut self, id: EntryId, meta: &Meta) -> bool {
        if id == self.root() {
            self.clear();
            self.account(id, meta);
            return meta.kind == Kind::Directory;
        }
        let mut child = std::mem::replace(&mut self.nodes[id.index as usize].first_child, NONE);
        while child != NONE {
            let next = self.nodes[child as usize].next_sibling;
            self.drop_subtree(self.id_at(child));
            child = next;
        }
        self.unaccount(id);
        let state = self.state_of(meta);
        let node = &mut self.nodes[id.index as usize];
        node.kind = meta.kind;
        node.state = state;
        self.account(id, meta);
        meta.kind == Kind::Directory && state == State::Ok
    }

    /// Empties the tree down to its root for a full rescan. Every other entry goes, with the room it
    /// took in the arena, and the next generation of ids starts, so the old ids resolve to `None`.
    fn clear(&mut self) {
        let root = &mut self.nodes[0];
        let name_len = root.name_len as usize;
        root.first_child = NONE;
        root.items = 0;
        root.sizes = Sizes::default();
        root.state = State::Ok;
        self.nodes.truncate(1);
        self.names.truncate(name_len);
        self.links.clear();
        self.link_keys.clear();
        self.matched.clear();
        self.blocked = 0;
        self.generation = self
            .generation
            .checked_add(1)
            .expect("fewer than 4 billion root rescans");
    }

    /// Marks a directory as unreadable. It loses its own allocation.
    pub(crate) fn mark_blocked(&mut self, id: EntryId) {
        if self.entry(id).is_none() {
            return;
        }
        self.unaccount(id);
        self.nodes[id.index as usize].state = State::Blocked;
        self.blocked += 1;
    }

    /// Returns the growth room of the entry and name buffers once a job is done.
    pub(crate) fn shrink_to_fit(&mut self) {
        let nodes = &self.nodes;
        self.matched.retain(|id| !nodes[id.index as usize].removed);
        self.nodes.shrink_to_fit();
        self.names.shrink_to_fit();
        self.matched.shrink_to_fit();
    }

    /// Sets the figures of the root's volume. `volume_root` says whether the root is its mount
    /// point.
    pub(crate) fn set_volume(&mut self, volume: Option<Volume>, volume_root: bool) {
        self.volume = volume;
        self.volume_root = volume_root;
    }

    /// The state a new entry starts in: a directory on another device is another volume.
    fn state_of(&self, meta: &Meta) -> State {
        if meta.kind == Kind::Directory && meta.dev != self.root_dev {
            State::OtherVolume
        } else {
            meta.state
        }
    }

    /// Adds a fresh entry as the first child of a live `parent` and accounts for it.
    fn attach(&mut self, parent: EntryId, name: &[u8], meta: &Meta) -> EntryId {
        let state = self.state_of(meta);
        let id = self.push_node(name, meta.kind, state, parent.index);
        let first = std::mem::replace(&mut self.nodes[parent.index as usize].first_child, id.index);
        let node = &mut self.nodes[id.index as usize];
        node.next_sibling = first;
        if meta.rule.is_some() && state == State::Ok {
            node.rule = meta.rule;
            self.matched.push(id);
        }
        self.for_ancestors(id, |node| node.items += 1);
        self.account(id, meta);
        id
    }

    fn push_node(&mut self, name: &[u8], kind: Kind, state: State, parent: u32) -> EntryId {
        let id = self.id_at(u32::try_from(self.nodes.len()).expect("fewer than 4 billion entries"));
        self.nodes.push(Node {
            name_start: u32::try_from(self.names.len()).expect("names fit in 4 GB"),
            name_len: u16::try_from(name.len()).expect("a name is at most NAME_MAX bytes"),
            kind,
            state,
            rule: None,
            removed: false,
            parent,
            first_child: NONE,
            next_sibling: NONE,
            items: 0,
            sizes: Sizes::default(),
        });
        self.names.extend_from_slice(name);
        id
    }

    /// Runs `f` on every ancestor of `id`, nearest first.
    fn for_ancestors(&mut self, id: EntryId, mut f: impl FnMut(&mut Node)) {
        let mut parent = self.nodes[id.index as usize].parent;
        while parent != NONE {
            let node = &mut self.nodes[parent as usize];
            f(node);
            parent = node.parent;
        }
    }

    /// Adds `sizes` to an entry and all its ancestors.
    fn grow(&mut self, id: EntryId, sizes: Sizes) {
        self.nodes[id.index as usize].sizes.add(sizes);
        self.for_ancestors(id, |node| node.sizes.add(sizes));
    }

    /// Gives a fresh entry its own sizes from `meta`, joining a hard link group if it has more
    /// than one link. The entry must have no children. A path joining a group whose file has
    /// changed size since its counted path was read moves the group to the new sizes.
    fn account(&mut self, id: EntryId, meta: &Meta) {
        let node = &self.nodes[id.index as usize];
        if node.state != State::Ok {
            return;
        }
        let own = Sizes {
            disk: meta.disk,
            logical: if meta.kind == Kind::Directory {
                0
            } else {
                meta.logical
            },
        };
        if meta.kind != Kind::Directory && meta.nlink > 1 {
            let key = (meta.dev, meta.ino);
            self.link_keys.insert(id, key);
            if let Some(group) = self.links.get_mut(&key) {
                group.others.push(id);
                let (counted, old) = (group.counted, std::mem::replace(&mut group.sizes, own));
                self.nodes[id.index as usize].state = State::Linked;
                if old != own {
                    self.shrink(counted, old);
                    self.grow(counted, own);
                }
                return;
            }
            self.links.insert(
                key,
                LinkGroup {
                    counted: id,
                    sizes: own,
                    others: Vec::new(),
                },
            );
        }
        self.grow(id, own);
    }

    /// Takes `sizes` out of an entry and all its ancestors.
    fn shrink(&mut self, id: EntryId, sizes: Sizes) {
        self.nodes[id.index as usize].sizes.sub(sizes);
        self.for_ancestors(id, |node| node.sizes.sub(sizes));
    }

    /// Takes an entry's own sizes back out of it and its ancestors, as if it had none. The entry
    /// must have no children. A counted hard link hands its sizes to another path.
    fn unaccount(&mut self, id: EntryId) {
        let own = std::mem::take(&mut self.nodes[id.index as usize].sizes);
        self.for_ancestors(id, |node| node.sizes.sub(own));
        self.leave_link_group(id);
        let node = &mut self.nodes[id.index as usize];
        if node.state == State::Blocked {
            self.blocked -= 1;
        }
        node.state = State::Ok;
    }

    /// Removes `id` from its hard link group. If it was the counted path, the first remaining
    /// path that isn't removed becomes counted and gets the sizes.
    fn leave_link_group(&mut self, id: EntryId) {
        let Some(key) = self.link_keys.remove(&id) else {
            return;
        };
        // Gone when its counted path left first in a subtree that holds all its paths.
        let Some(group) = self.links.get_mut(&key) else {
            return;
        };
        if group.counted != id {
            group.others.retain(|other| *other != id);
            return;
        }
        let nodes = &self.nodes;
        group
            .others
            .retain(|other| !nodes[other.index as usize].removed);
        if group.others.is_empty() {
            self.links.remove(&key);
            return;
        }
        let promoted = group.others.remove(0);
        group.counted = promoted;
        let sizes = group.sizes;
        self.nodes[promoted.index as usize].state = State::Ok;
        self.grow(promoted, sizes);
    }

    /// Takes `id` out of its parent's child list.
    fn unlink(&mut self, id: EntryId) {
        let parent = self.nodes[id.index as usize].parent as usize;
        let next = self.nodes[id.index as usize].next_sibling;
        if self.nodes[parent].first_child == id.index {
            self.nodes[parent].first_child = next;
            return;
        }
        let mut child = self.nodes[parent].first_child;
        while child != NONE {
            let node = &mut self.nodes[child as usize];
            if node.next_sibling == id.index {
                node.next_sibling = next;
                return;
            }
            child = node.next_sibling;
        }
    }

    /// Subtracts a subtree from its ancestors and marks it removed. The caller has already taken
    /// it out of its parent's child list.
    fn drop_subtree(&mut self, top: EntryId) {
        let (sizes, items) = {
            let node = &self.nodes[top.index as usize];
            (node.sizes, node.items + 1)
        };
        self.for_ancestors(top, |node| {
            node.sizes.sub(sizes);
            node.items -= items;
        });
        let mut subtree = vec![top];
        let mut index = 0;
        while index < subtree.len() {
            let id = subtree[index];
            subtree.extend(self.children(id));
            index += 1;
        }
        // Everything is marked first, so a counted hard link is never promoted to a path that is
        // about to go too.
        for id in &subtree {
            let node = &mut self.nodes[id.index as usize];
            node.removed = true;
            if node.state == State::Blocked {
                self.blocked -= 1;
            }
        }
        for id in subtree {
            self.leave_link_group(id);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::TreeBuilder;

    /// Every directory equals the sums of its children (builder directories have no own
    /// allocation) and counts the entries below it.
    pub(crate) fn assert_consistent(tree: &Tree) {
        fn check(tree: &Tree, id: EntryId) -> (Sizes, u64) {
            let mut sizes = Sizes::default();
            let mut items = 0;
            for child in tree.children(id) {
                let (child_sizes, child_items) = check(tree, child);
                sizes.add(child_sizes);
                items += child_items + 1;
            }
            let entry = tree.entry(id).unwrap();
            if entry.kind() == Kind::Directory {
                assert!(entry.sizes().disk >= sizes.disk, "{:?}", tree.path(id));
                assert_eq!(entry.sizes().logical, sizes.logical, "{:?}", tree.path(id));
                assert_eq!(entry.items(), items, "{:?}", tree.path(id));
            }
            (entry.sizes(), entry.items())
        }
        check(tree, tree.root());
    }

    fn find(tree: &Tree, path: &str) -> EntryId {
        let mut id = tree.root();
        for part in path.split('/') {
            id = tree
                .children(id)
                .find(|child| tree.entry(*child).unwrap().name() == part)
                .unwrap_or_else(|| panic!("{path} exists"));
        }
        id
    }

    #[test]
    fn root_rescan_reuses_the_arena_and_retires_old_ids() {
        use crate::{Event, Outcome, Scan, ScanOptions};
        use std::sync::mpsc;

        let dir = tempfile::tempdir().unwrap();
        for name in ["a/one", "a/two", "b/three"] {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
        let (sender, events) = mpsc::channel();
        let (mut scan, job) = Scan::start(dir.path(), ScanOptions::default(), move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
        let wait = |job| loop {
            if let Event::Done { job: done, outcome } = events.recv().unwrap()
                && done == job
            {
                assert_eq!(outcome, Outcome::Finished);
                return;
            }
        };
        wait(job);
        let root = scan.read().root();
        let old = find(&scan.read(), "a/one");
        let lengths = |tree: &Tree| (tree.nodes.len(), tree.names.len());

        wait(scan.rescan(root));
        let once = lengths(&scan.read());
        wait(scan.rescan(root));
        let tree = scan.read();
        assert_eq!(lengths(&tree), once);
        assert_eq!(once.0, 6, "the root and five entries");
        assert!(tree.entry(old).is_none());
        assert_eq!(tree.root(), root);
        let new = find(&tree, "a/one");
        assert_ne!(new, old);
        assert_eq!(tree.path(new), Some(dir.path().join("a/one")));
        assert_eq!(tree.entry(root).unwrap().items(), 5);
        assert_consistent(&tree);
    }

    #[test]
    fn node_stays_small() {
        assert_eq!(std::mem::size_of::<Node>(), 48);
    }

    #[test]
    fn children_sort_by_size_in_each_mode() {
        let tree = TreeBuilder::new("/r")
            .file("a", 100, 1)
            .file("b", 10, 1000)
            .file("c", 10, 5)
            .build();
        let names = |mode| {
            tree.children_by_size(tree.root(), mode)
                .into_iter()
                .map(|id| tree.entry(id).unwrap().name().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(SizeMode::Disk), ["a", "b", "c"]);
        assert_eq!(names(SizeMode::Logical), ["b", "c", "a"]);
    }

    #[test]
    fn hard_link_counts_once_and_moves_on_remove() {
        let mut tree = TreeBuilder::new("/r")
            .hard_link("x/one", 4096, 4000, 7)
            .hard_link("y/two", 4096, 4000, 7)
            .file("y/other", 10, 10)
            .build();
        assert_eq!(tree.totals().disk, 4106);
        let one = find(&tree, "x/one");
        let two = find(&tree, "y/two");
        assert_eq!(tree.entry(one).unwrap().state(), State::Ok);
        assert_eq!(tree.entry(two).unwrap().state(), State::Linked);
        assert_eq!(tree.entry(two).unwrap().size(SizeMode::Disk), 0);
        assert_consistent(&tree);

        assert!(tree.remove(find(&tree, "x")));
        assert_eq!(tree.entry(one).map(|_| ()), None);
        assert_eq!(tree.entry(two).unwrap().state(), State::Ok);
        assert_eq!(
            tree.entry(find(&tree, "y")).unwrap().size(SizeMode::Disk),
            4106
        );
        assert_eq!(tree.totals().disk, 4106);
        assert_consistent(&tree);
    }

    #[test]
    fn removing_a_subtree_with_both_links_drops_the_file() {
        let mut tree = TreeBuilder::new("/r")
            .hard_link("x/one", 4096, 4000, 7)
            .hard_link("x/two", 4096, 4000, 7)
            .file("z", 1, 1)
            .build();
        tree.remove(find(&tree, "x"));
        assert_eq!(
            tree.totals(),
            Sizes {
                disk: 1,
                logical: 1
            }
        );
        assert_eq!(tree.entry(tree.root()).unwrap().items(), 1);
        assert!(tree.links.is_empty());
    }

    #[test]
    fn removing_a_subtree_that_reaches_the_counted_link_first_drops_the_file() {
        // `a` is older than `b`, so the subtree is walked `b` first, where `one` is counted.
        let mut tree = TreeBuilder::new("/r")
            .dir("x/a")
            .hard_link("x/b/one", 4096, 4000, 7)
            .hard_link("x/a/two", 4096, 4000, 7)
            .file("z", 1, 1)
            .build();
        assert!(tree.remove(find(&tree, "x")));
        assert_eq!(
            tree.totals(),
            Sizes {
                disk: 1,
                logical: 1
            }
        );
        assert!(tree.links.is_empty() && tree.link_keys.is_empty());
        assert_consistent(&tree);
    }

    #[test]
    fn remove_updates_ancestors_and_blocked_count() {
        let mut tree = TreeBuilder::new("/r")
            .file("a/b/c", 100, 50)
            .file("a/d", 10, 5)
            .blocked("a/b/locked")
            .build();
        assert_eq!(tree.blocked_count(), 1);
        let b = find(&tree, "a/b");
        assert!(tree.remove(b));
        assert!(!tree.remove(b));
        assert!(!tree.remove(tree.root()));
        assert_eq!(tree.blocked_count(), 0);
        assert_eq!(
            tree.totals(),
            Sizes {
                disk: 10,
                logical: 5
            }
        );
        assert_eq!(tree.entry(find(&tree, "a")).unwrap().items(), 1);
        assert_eq!(tree.path(find(&tree, "a/d")), Some(PathBuf::from("/r/a/d")));
        assert_consistent(&tree);
    }
}
