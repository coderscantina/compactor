//! The entry tree: a compact arena of entries with sizes kept consistent on every change.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::ffi::OsStr;
use std::num::NonZeroU16;
use std::ops::{Index, IndexMut};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::attr::{Listing, Meta};
use crate::index_set::IndexSet;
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

impl EntryId {
    /// The entry's 32-bit slot index inside its tree generation.
    pub fn slot(self) -> u32 {
        self.index
    }

    /// Reconstructs an id in the same generation at another slot.
    pub fn with_slot(self, slot: u32) -> EntryId {
        EntryId {
            index: slot,
            generation: self.generation,
        }
    }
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
    /// A file whose blocks are all shared with a clone counted at another path. Its sizes are zero.
    Cloned,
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
/// How many files the kept list of largest files holds, in each size mode.
pub const TOP_FILES: usize = 1_000;
/// Bit 31 of [`DirData::child_len`]: children live in a linked list of [`ChildRun`]s instead of
/// one contiguous span.
const CHILD_MULTI_RUN: u32 = 1 << 31;

/// 16 bytes. Per-entry flags live in [`Tree::flags`], names in [`Tree::names`], directory totals
/// and child spans in [`Tree::dirs`], and link/clone chains in [`Tree::link_nodes`].
struct Node {
    /// Modification time in seconds since 1970, for a directory the newest of its own and of
    /// everything below it. 0 when unknown.
    modified: u32,
    /// Where the name starts in the name buffer, at its length prefix.
    name_start: u32,
    parent: u32,
    /// Depends on kind and flags:
    /// - Directory: index into [`Tree::dirs`].
    /// - Non-directory with [`FLAG_EXTRA`]: index into [`Tree::link_nodes`].
    /// - Non-directory with [`FLAG_BIG`]: index into [`Tree::extra_sizes`].
    /// - Plain file: logical size (`disk == round_up_4k(logical)`).
    /// - Plain symlink or other: logical size (`disk == 0`).
    payload: u32,
}

/// Bits 0 and 1 of a node's flags byte hold the kind, bits 2 to 4 the state.
const FLAG_STATE_SHIFT: u8 = 2;
const FLAG_REMOVED: u8 = 1 << 5;
/// Non-directory without [`FLAG_EXTRA`]: sizes live in [`Tree::extra_sizes`] at `node.payload`.
const FLAG_BIG: u8 = 1 << 6;
/// On a directory: tagged with a reclaimable rule in [`Tree::dir_rules`].
/// On a non-directory: belongs to a link/clone group (`node.payload` indexes [`Tree::link_nodes`]).
const FLAG_EXTRA: u8 = 1 << 7;

fn make_flags(kind: Kind, state: State) -> u8 {
    kind_bits(kind) | state_bits(state) << FLAG_STATE_SHIFT
}

fn kind_bits(kind: Kind) -> u8 {
    match kind {
        Kind::File => 0,
        Kind::Directory => 1,
        Kind::Symlink => 2,
        Kind::Other => 3,
    }
}

fn state_bits(state: State) -> u8 {
    match state {
        State::Ok => 0,
        State::Blocked => 1,
        State::OtherVolume => 2,
        State::Linked => 3,
        State::Cloned => 4,
    }
}

fn kind_of(flags: u8) -> Kind {
    match flags & 0b11 {
        0 => Kind::File,
        1 => Kind::Directory,
        2 => Kind::Symlink,
        _ => Kind::Other,
    }
}

fn set_kind_bits(flags: &mut u8, kind: Kind) {
    *flags = *flags & !0b11 | kind_bits(kind);
}

fn state_of(flags: u8) -> State {
    match (flags >> FLAG_STATE_SHIFT) & 0b111 {
        0 => State::Ok,
        1 => State::Blocked,
        2 => State::OtherVolume,
        3 => State::Linked,
        _ => State::Cloned,
    }
}

fn set_state_bits(flags: &mut u8, state: State) {
    *flags = *flags & !(0b111 << FLAG_STATE_SHIFT) | state_bits(state) << FLAG_STATE_SHIFT;
}

/// APFS 4 KiB block allocation for a regular non-sparse, uncompressed file.
fn round_up_4k(logical: u64) -> u64 {
    logical.div_ceil(4096) * 4096
}

/// Whether `sizes` can be reconstructed from a single `u32` logical size for `kind`.
fn fits_compact_size(kind: Kind, sizes: Sizes) -> bool {
    sizes.logical <= u64::from(u32::MAX)
        && match kind {
            Kind::File => sizes.disk == round_up_4k(sizes.logical),
            _ => sizes.disk == 0,
        }
}

/// Per-directory totals, descendant count and children. 28 bytes, allocated only for directories.
#[derive(Default)]
#[repr(C, packed(4))]
struct DirData {
    disk: u64,
    logical: u64,
    items: u32,
    /// First child index when `child_len & CHILD_MULTI_RUN == 0`, otherwise head index into
    /// [`Tree::child_runs`].
    child_start: u32,
    /// Child count for a single contiguous span, or [`CHILD_MULTI_RUN`].
    child_len: u32,
}

/// One contiguous span of child node indexes for a directory that received multiple non-adjacent
/// batches (directories over 4,096 entries or single-entry builder inserts).
struct ChildRun {
    start: u32,
    len: u32,
    next: u32,
}

/// Link-group membership for one non-directory path. Allocated only for linked or cloned files.
struct LinkNode {
    group: u32,
    /// Next node index in the group's arrival-order chain, or [`NONE`].
    next: u32,
}

/// Fixed-size paged storage that grows by appending chunks instead of reallocating and copying
/// one large contiguous buffer. Eliminates peak memory doubling and macOS `Malloc Large`
/// fragmentation. Chunk 0 grows dynamically up to `1 << SHIFT` so small trees stay tiny; later
/// chunks allocate at full chunk size.
struct ChunkedVec<T, const SHIFT: usize> {
    chunks: Vec<Vec<T>>,
    len: usize,
}

impl<T, const SHIFT: usize> Default for ChunkedVec<T, SHIFT> {
    fn default() -> Self {
        Self {
            chunks: Vec::new(),
            len: 0,
        }
    }
}

impl<T, const SHIFT: usize> ChunkedVec<T, SHIFT> {
    const CHUNK: usize = 1 << SHIFT;
    const MASK: usize = Self::CHUNK - 1;

    fn len(&self) -> usize {
        self.len
    }

    fn push(&mut self, value: T) {
        let needs_chunk = self.chunks.last().is_none_or(|c| c.len() == Self::CHUNK);
        if needs_chunk {
            let cap = if self.chunks.is_empty() {
                0
            } else {
                Self::CHUNK
            };
            self.chunks.push(Vec::with_capacity(cap));
        }
        let chunk = self.chunks.last_mut().expect("chunk exists");
        if chunk.len() == chunk.capacity() && chunk.capacity() < Self::CHUNK {
            let grow = (chunk.capacity() * 2).clamp(64, Self::CHUNK);
            chunk.reserve_exact(grow - chunk.len());
        }
        chunk.push(value);
        self.len += 1;
    }

    fn get(&self, index: usize) -> Option<&T> {
        if index >= self.len {
            return None;
        }
        Some(&self.chunks[index >> SHIFT][index & Self::MASK])
    }

    fn iter(&self) -> impl Iterator<Item = &T> {
        self.chunks.iter().flat_map(|chunk| chunk.iter())
    }

    fn truncate(&mut self, new_len: usize) {
        if new_len >= self.len {
            return;
        }
        self.len = new_len;
        if new_len == 0 {
            self.chunks.clear();
            return;
        }
        let keep_chunks = new_len.div_ceil(Self::CHUNK);
        self.chunks.truncate(keep_chunks);
        let tail = new_len & Self::MASK;
        if tail != 0 {
            self.chunks[keep_chunks - 1].truncate(tail);
        }
    }

    fn clear(&mut self) {
        self.chunks.clear();
        self.len = 0;
    }

    fn shrink_to_fit(&mut self) {
        if let Some(last) = self.chunks.last_mut() {
            last.shrink_to_fit();
        }
        self.chunks.shrink_to_fit();
    }
}

impl<T, const SHIFT: usize> Index<usize> for ChunkedVec<T, SHIFT> {
    type Output = T;

    #[inline]
    fn index(&self, index: usize) -> &T {
        &self.chunks[index >> SHIFT][index & Self::MASK]
    }
}

impl<T, const SHIFT: usize> IndexMut<usize> for ChunkedVec<T, SHIFT> {
    #[inline]
    fn index_mut(&mut self, index: usize) -> &mut T {
        &mut self.chunks[index >> SHIFT][index & Self::MASK]
    }
}

/// 256 KiB per name chunk. A name never straddles two chunks so lookups return `&[u8]` directly.
const NAME_CHUNK_SHIFT: usize = 18;
const NAME_CHUNK_SIZE: usize = 1 << NAME_CHUNK_SHIFT;
const NAME_CHUNK_MASK: usize = NAME_CHUNK_SIZE - 1;

/// The names of all entries in fixed-size chunks, each as a LEB128 length and its bytes. A name
/// already stored is returned by its existing offset: most names in a developer's folder repeat
/// (`index.js`, `package.json`). On `~/Development` 18 bytes of names per entry hold 6.6 unique.
#[derive(Default)]
struct Names {
    chunks: Vec<Vec<u8>>,
    /// The encoded offsets `(chunk_idx << NAME_CHUNK_SHIFT) | byte_offset` of distinct names,
    /// kept for the tree's life.
    seen: IndexSet,
}

impl Names {
    fn get(&self, start: u32) -> &[u8] {
        Self::name_at(&self.chunks, start)
    }

    fn name_at(chunks: &[Vec<u8>], start: u32) -> &[u8] {
        let chunk = &chunks[(start as usize) >> NAME_CHUNK_SHIFT];
        let offset = (start as usize) & NAME_CHUNK_MASK;
        let (len, at) = Self::length(chunk, offset);
        &chunk[at..at + len]
    }

    /// The length at `at` and where the name's bytes begin.
    fn length(bytes: &[u8], mut at: usize) -> (usize, usize) {
        let (mut len, mut shift) = (0usize, 0);
        loop {
            let byte = bytes[at];
            at += 1;
            len |= usize::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return (len, at);
            }
            shift += 7;
        }
    }

    fn leb128_len(mut n: usize) -> usize {
        let mut bytes = 1;
        while n >= 0x80 {
            n >>= 7;
            bytes += 1;
        }
        bytes
    }

    /// Stores `name` and returns its encoded start, or the start of an earlier copy.
    fn add(&mut self, name: &[u8]) -> u32 {
        let needed = Self::leb128_len(name.len()) + name.len();
        let fits_last = self
            .chunks
            .last()
            .is_some_and(|c| c.len() + needed <= NAME_CHUNK_SIZE);
        let candidate_usize = if fits_last {
            let chunk_idx = self.chunks.len() - 1;
            (chunk_idx << NAME_CHUNK_SHIFT) | self.chunks[chunk_idx].len()
        } else {
            self.chunks.len() << NAME_CHUNK_SHIFT
        };
        let start = u32::try_from(candidate_usize).expect("names fit in 4 GB");
        let chunks = &self.chunks;
        let found = self.seen.insert(
            start,
            hash(name),
            |member| Self::name_at(chunks, member) == name,
            |member| hash(Self::name_at(chunks, member)),
        );
        if found != start {
            return found;
        }
        if !fits_last {
            let cap = if self.chunks.is_empty() {
                needed.next_power_of_two().clamp(256, NAME_CHUNK_SIZE)
            } else {
                NAME_CHUNK_SIZE.max(needed)
            };
            self.chunks.push(Vec::with_capacity(cap));
        }
        let chunk = self.chunks.last_mut().expect("chunk exists");
        if chunk.len() + needed > chunk.capacity() && chunk.capacity() < NAME_CHUNK_SIZE {
            let grow = (chunk.len() + needed)
                .next_power_of_two()
                .clamp(256, NAME_CHUNK_SIZE);
            chunk.reserve_exact(grow - chunk.len());
        }
        let mut len = name.len();
        loop {
            let byte = (len & 0x7f) as u8;
            len >>= 7;
            if len == 0 {
                chunk.push(byte);
                break;
            }
            chunk.push(byte | 0x80);
        }
        chunk.extend_from_slice(name);
        start
    }

    fn shrink_to_fit(&mut self) {
        if let Some(last) = self.chunks.last_mut() {
            last.shrink_to_fit();
        }
        self.chunks.shrink_to_fit();
    }

    /// Keeps only the first name, the root's. The root's is a path with `/`, so no entry's name
    /// can equal it and the set starts empty, keeping its room for the rescan.
    fn keep_root(&mut self) {
        if let Some(first) = self.chunks.first_mut() {
            let (len, at) = Self::length(first, 0);
            first.truncate(at + len);
            self.chunks.truncate(1);
        }
        self.seen.clear();
    }

    #[cfg(test)]
    fn total_bytes(&self) -> usize {
        self.chunks.iter().map(Vec::len).sum()
    }
}

/// FNV-1a, 64 bits: short names hash fast and spread well enough for one lookup.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Identifies the blocks several paths share: a hard-linked file by inode, or full APFS clones by
/// clone id. No device: the scan never descends into another one. 12 bytes, packed, because
/// clone-heavy folders such as pnpm projects hold many of these keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(C, packed(4))]
struct FileKey {
    id: u64,
    clone: bool,
}

impl FileKey {
    /// Inodes and clone ids are often sequential: the multiply spreads them over the low bits the
    /// lookup uses.
    fn hash(self) -> u64 {
        (self.id ^ u64::from(self.clone) << 63).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32
    }
}

const GROUP_FLAG_CLONE: u8 = 1 << 0;
const GROUP_FLAG_BIG: u8 = 1 << 1;
const GROUP_FLAG_ZERO_DISK: u8 = 1 << 2;

/// The paths of one hard-linked file or one set of full clones, chained in arrival order through
/// [`Tree::link_nodes`]. The group itself carries the file's sizes; the first path counts them. A
/// vacant group has no first path and links to the next vacancy. 24 bytes, packed like its key.
#[repr(C, packed(4))]
struct LinkGroup {
    id: u64,
    first: u32,
    last_or_next_vacant: u32,
    /// Logical size when `flags & GROUP_FLAG_BIG == 0`, otherwise index into [`Tree::extra_sizes`].
    size_payload: u32,
    /// A hard-linked file's link count as the file system gave it, to tell when a path lies
    /// outside the scan. Zero for clones, which carry no count.
    links: u16,
    flags: u8,
}

impl LinkGroup {
    fn is_clone(&self) -> bool {
        self.flags & GROUP_FLAG_CLONE != 0
    }

    fn key(&self) -> FileKey {
        FileKey {
            id: self.id,
            clone: self.is_clone(),
        }
    }
}

/// The result of a scan. Read it through [`crate::Scan::read`] while a scan runs.
///
/// After every change, each directory's sizes equal its own allocation plus the sums of its
/// children, and its item count equals the number of entries below it.
pub struct Tree {
    /// 16,384 nodes = 256 KiB per chunk.
    nodes: ChunkedVec<Node, 14>,
    /// Per-entry kind, state and bit flags, parallel to `nodes`. 16 KiB per chunk.
    flags: ChunkedVec<u8, 14>,
    /// Per-directory totals, item count and child spans, indexed by `Node::payload`.
    /// 8,192 dirs = 224 KiB per chunk.
    dirs: ChunkedVec<DirData, 13>,
    /// Extra child spans for directories that received multiple non-contiguous batches.
    child_runs: Vec<ChildRun>,
    names: Names,
    /// Exact `(disk, logical)` sizes for non-directories that don't fit the compact 4 KiB /
    /// zero-disk encoding (sparse, compressed, non-4K volumes, > 4 GiB, or test fixtures).
    extra_sizes: Vec<Sizes>,
    /// The largest counted files outside matches, in each [`SizeMode`], kept while entries
    /// arrive so the largest files lens needs no pass over the tree. `top_valid` turns false when
    /// an entry is removed or changes size; then the list is rebuilt when the job ends.
    top: [BinaryHeap<Reverse<(u64, u32)>>; 2],
    top_valid: bool,
    /// The groups by key, one per inode or clone id.
    links: IndexSet,
    /// 8,192 groups = 192 KiB per chunk.
    groups: ChunkedVec<LinkGroup, 13>,
    vacant_group: u32,
    /// Group membership chain entries, allocated only for linked or cloned files.
    /// 16,384 entries = 128 KiB per chunk.
    link_nodes: ChunkedVec<LinkNode, 14>,
    vacant_link_node: u32,
    blocked: u64,
    root_dev: u64,
    volume: Option<Volume>,
    /// The root is the volume's mount point, symlinks resolved.
    volume_root: bool,
    /// The generation of the ids handed out since the last root rescan.
    generation: u32,
    /// Reclaimable rule id for tagged directories (flagged [`FLAG_EXTRA`]), by node index.
    dir_rules: HashMap<u32, RuleId>,
    /// Entries tagged with a rule, in insertion order. Removed ones are skipped on reading and
    /// dropped when a job ends.
    matched: Vec<EntryId>,
    /// The rules of the latest job, for the labels of the tags.
    rules: Option<Arc<RuleSet>>,
}

struct ChildrenIter<'a> {
    tree: &'a Tree,
    cur: u32,
    end: u32,
    next_run: u32,
}

impl Iterator for ChildrenIter<'_> {
    type Item = EntryId;

    fn next(&mut self) -> Option<EntryId> {
        loop {
            while self.cur < self.end {
                let idx = self.cur;
                self.cur += 1;
                if self.tree.flags[idx as usize] & FLAG_REMOVED == 0 {
                    return Some(self.tree.id_at(idx));
                }
            }
            if self.next_run == NONE {
                return None;
            }
            let run = &self.tree.child_runs[self.next_run as usize];
            self.cur = run.start;
            self.end = run.start + run.len;
            self.next_run = run.next;
        }
    }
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

    fn flags(&self) -> u8 {
        self.tree.flags[self.id.index as usize]
    }

    pub fn id(&self) -> EntryId {
        self.id
    }

    /// The file name. For the root, the full root path.
    pub fn name(&self) -> &'a OsStr {
        OsStr::from_bytes(self.tree.names.get(self.node().name_start))
    }

    /// A key for the entry's name: the tree stores each name once, so entries with equal names
    /// have equal keys. Lets a caller handle each distinct name once. Keys of entries from before
    /// a root rescan may name something else after it.
    pub fn name_key(&self) -> u32 {
        self.node().name_start
    }

    pub fn kind(&self) -> Kind {
        kind_of(self.flags())
    }

    pub fn state(&self) -> State {
        state_of(self.flags())
    }

    pub fn sizes(&self) -> Sizes {
        self.tree.sizes_at(self.id.index)
    }

    /// When the entry was last modified, for a directory the newest change at any depth below it.
    /// `None` when unknown, such as for entries listed by the root helper.
    pub fn modified(&self) -> Option<SystemTime> {
        let secs = self.node().modified;
        (secs != 0).then(|| UNIX_EPOCH + Duration::from_secs(secs.into()))
    }

    pub fn size(&self, mode: SizeMode) -> u64 {
        self.sizes().get(mode)
    }

    /// The number of entries below this one, at any depth. Zero for anything but a directory.
    pub fn items(&self) -> u64 {
        self.tree.items_at(self.id.index).into()
    }

    /// The reclaimable rule that tags this directory.
    pub fn rule(&self) -> Option<RuleId> {
        let flags = self.flags();
        (kind_of(flags) == Kind::Directory && flags & FLAG_EXTRA != 0)
            .then(|| self.tree.dir_rules.get(&self.id.index).copied())
            .flatten()
    }

    /// The label of the rule that tags this directory, from the rules of the latest job.
    pub fn rule_label(&self) -> Option<&'a str> {
        self.tree.rules.as_deref()?.label(self.rule()?)
    }

    /// The full path, see [`Tree::path`].
    pub fn path(&self) -> Option<PathBuf> {
        self.tree.path(self.id)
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
            nodes: ChunkedVec::default(),
            flags: ChunkedVec::default(),
            dirs: ChunkedVec::default(),
            child_runs: Vec::new(),
            names: Names::default(),
            extra_sizes: Vec::new(),
            top: Default::default(),
            top_valid: true,
            links: IndexSet::default(),
            groups: ChunkedVec::default(),
            vacant_group: NONE,
            link_nodes: ChunkedVec::default(),
            vacant_link_node: NONE,
            blocked: 0,
            root_dev,
            volume,
            volume_root: false,
            generation: 1,
            dir_rules: HashMap::new(),
            matched: Vec::new(),
            rules: None,
        };
        tree.push_node(root.as_bytes(), Kind::Directory, State::Ok, NONE, 0);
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
        let flags = *self.flags.get(id.index as usize)?;
        (flags & FLAG_REMOVED == 0).then_some(Entry { tree: self, id })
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
        self.sizes_at(0)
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

    /// An O(1) stamp that changes whenever direct children are added to `id` (or its child list
    /// is reset). Lets views skip re-iterating a directory's children when only deeper subtrees
    /// changed.
    pub fn children_stamp(&self, id: EntryId) -> u64 {
        let Some(entry) = self.entry(id) else {
            return 0;
        };
        if entry.kind() != Kind::Directory {
            return 0;
        }
        let dir = &self.dirs[entry.node().payload as usize];
        let start = dir.child_start;
        let len = dir.child_len;
        if len & CHILD_MULTI_RUN == 0 {
            u64::from(start) << 32 | u64::from(len)
        } else {
            let head_len = self.child_runs[start as usize].len;
            u64::from(start) << 32 | u64::from(head_len | CHILD_MULTI_RUN)
        }
    }

    /// The children of a directory, unsorted.
    pub fn children(&self, id: EntryId) -> impl Iterator<Item = EntryId> + '_ {
        let (cur, end, next_run) = match self.entry(id) {
            Some(entry) if entry.kind() == Kind::Directory => {
                let dir = &self.dirs[entry.node().payload as usize];
                if dir.child_len == 0 {
                    (0, 0, NONE)
                } else if dir.child_len & CHILD_MULTI_RUN == 0 {
                    (dir.child_start, dir.child_start + dir.child_len, NONE)
                } else {
                    let run = &self.child_runs[dir.child_start as usize];
                    (run.start, run.start + run.len, run.next)
                }
            }
            _ => (0, 0, NONE),
        };
        ChildrenIter {
            tree: self,
            cur,
            end,
            next_run,
        }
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
            total.add(self.sizes_at(id.index));
        }
        total
    }

    /// The `limit` largest files in `mode`, largest first, ties by name. Everything inside a
    /// reclaimable match is left out, and so are linked and cloned paths, whose size counts at
    /// another path. Up to [`TOP_FILES`] they come from the list kept while entries arrive;
    /// after a removal or a size change, until the job ends, from one pass over the tree.
    pub fn largest_files(&self, limit: usize, mode: SizeMode) -> Vec<EntryId> {
        let mut files: Vec<EntryId> = if self.top_valid && limit <= TOP_FILES {
            self.top[mode as usize]
                .iter()
                .map(|Reverse((_, index))| self.id_at(*index))
                .collect()
        } else {
            self.scan_largest(limit, mode)
                .into_iter()
                .map(|Reverse((_, index))| self.id_at(index))
                .collect()
        };
        files.sort_by(|a, b| {
            let (a, b) = (Entry { tree: self, id: *a }, Entry { tree: self, id: *b });
            b.size(mode)
                .cmp(&a.size(mode))
                .then_with(|| a.name().cmp(b.name()))
        });
        files.truncate(limit);
        files
    }

    /// One pass over the tree for the `limit` largest counted files outside matches.
    fn scan_largest(&self, limit: usize, mode: SizeMode) -> BinaryHeap<Reverse<(u64, u32)>> {
        let mut heap = BinaryHeap::with_capacity(limit + 1);
        let mut stack = vec![0u32];
        while let Some(dir_node) = stack.pop() {
            for child in self.children(self.id_at(dir_node)) {
                let idx = child.index;
                let flags = self.flags[idx as usize];
                let kind = kind_of(flags);
                if kind == Kind::Directory {
                    if flags & FLAG_EXTRA == 0 {
                        stack.push(idx);
                    }
                } else if kind == Kind::File && state_of(flags) == State::Ok {
                    heap.push(Reverse((self.sizes_at(idx).get(mode), idx)));
                    if heap.len() > limit {
                        heap.pop();
                    }
                }
            }
        }
        heap
    }

    /// Offers a counted file to the kept list of largest files.
    fn offer_top(&mut self, index: u32, sizes: Sizes) {
        for mode in [SizeMode::Disk, SizeMode::Logical] {
            let heap = &mut self.top[mode as usize];
            let size = sizes.get(mode);
            if heap.len() < TOP_FILES {
                heap.push(Reverse((size, index)));
            } else if heap.peek().is_some_and(|Reverse((least, _))| *least < size) {
                heap.pop();
                heap.push(Reverse((size, index)));
            }
        }
    }

    fn items_at(&self, index: u32) -> u32 {
        if kind_of(self.flags[index as usize]) == Kind::Directory {
            self.dirs[self.nodes[index as usize].payload as usize].items
        } else {
            0
        }
    }

    fn group_sizes(&self, slot: u32) -> Sizes {
        let group = &self.groups[slot as usize];
        let payload = group.size_payload;
        if group.flags & GROUP_FLAG_BIG != 0 {
            self.extra_sizes[payload as usize]
        } else {
            let logical = u64::from(payload);
            let disk = if group.flags & GROUP_FLAG_ZERO_DISK != 0 {
                0
            } else {
                round_up_4k(logical)
            };
            Sizes { disk, logical }
        }
    }

    fn set_group_sizes(&mut self, slot: u32, kind: Kind, sizes: Sizes) {
        if self.groups[slot as usize].flags & GROUP_FLAG_BIG != 0 {
            let extra = self.groups[slot as usize].size_payload as usize;
            self.extra_sizes[extra] = sizes;
            return;
        }
        if fits_compact_size(kind, sizes) {
            let group = &mut self.groups[slot as usize];
            group.size_payload = sizes.logical as u32;
            if kind == Kind::File {
                group.flags &= !GROUP_FLAG_ZERO_DISK;
            } else {
                group.flags |= GROUP_FLAG_ZERO_DISK;
            }
        } else {
            let extra = u32::try_from(self.extra_sizes.len()).expect("fewer than 4 billion sizes");
            self.extra_sizes.push(sizes);
            let group = &mut self.groups[slot as usize];
            group.flags |= GROUP_FLAG_BIG;
            group.size_payload = extra;
        }
    }

    /// Both sizes of the node at `index`.
    fn sizes_at(&self, index: u32) -> Sizes {
        let flags = self.flags[index as usize];
        let kind = kind_of(flags);
        let payload = self.nodes[index as usize].payload;
        if kind == Kind::Directory {
            let dir = &self.dirs[payload as usize];
            return Sizes {
                disk: dir.disk,
                logical: dir.logical,
            };
        }
        if flags & FLAG_EXTRA != 0 {
            if state_of(flags) != State::Ok {
                return Sizes::default();
            }
            let slot = self.link_nodes[payload as usize].group;
            return self.group_sizes(slot);
        }
        if flags & FLAG_BIG != 0 {
            return self.extra_sizes[payload as usize];
        }
        let logical = u64::from(payload);
        let disk = if kind == Kind::File {
            round_up_4k(logical)
        } else {
            0
        };
        Sizes { disk, logical }
    }

    /// Sets the sizes of a non-group entry (directory or plain non-directory).
    fn set_own_sizes(&mut self, index: u32, sizes: Sizes) {
        let flags = self.flags[index as usize];
        let kind = kind_of(flags);
        if kind == Kind::Directory {
            let dir = &mut self.dirs[self.nodes[index as usize].payload as usize];
            dir.disk = sizes.disk;
            dir.logical = sizes.logical;
            return;
        }
        debug_assert!(flags & FLAG_EXTRA == 0);
        if fits_compact_size(kind, sizes) {
            self.flags[index as usize] &= !FLAG_BIG;
            self.nodes[index as usize].payload = sizes.logical as u32;
        } else if flags & FLAG_BIG != 0 {
            let extra = self.nodes[index as usize].payload as usize;
            self.extra_sizes[extra] = sizes;
        } else {
            let extra = u32::try_from(self.extra_sizes.len()).expect("fewer than 4 billion sizes");
            self.extra_sizes.push(sizes);
            self.flags[index as usize] |= FLAG_BIG;
            self.nodes[index as usize].payload = extra;
        }
    }

    /// Adds `sizes` to every ancestor of `index`, or subtracts them.
    fn change_ancestors(&mut self, index: u32, sizes: Sizes, add: bool) {
        if sizes == Sizes::default() {
            return;
        }
        let mut parent = self.nodes[index as usize].parent;
        while parent != NONE {
            let dir_idx = self.nodes[parent as usize].payload as usize;
            let dir = &mut self.dirs[dir_idx];
            let mut cur = Sizes {
                disk: dir.disk,
                logical: dir.logical,
            };
            if add {
                cur.add(sizes);
            } else {
                cur.sub(sizes);
            }
            dir.disk = cur.disk;
            dir.logical = cur.logical;
            parent = self.nodes[parent as usize].parent;
        }
    }

    /// Records the contiguous node span `start..start + len` as children of `parent`.
    fn add_child_span(&mut self, parent: u32, start: u32, len: u32) {
        if len == 0 {
            return;
        }
        let dir_idx = self.nodes[parent as usize].payload as usize;
        let child_len = self.dirs[dir_idx].child_len;
        let child_start = self.dirs[dir_idx].child_start;
        if child_len == 0 {
            self.dirs[dir_idx].child_start = start;
            self.dirs[dir_idx].child_len = len;
            return;
        }
        if child_len & CHILD_MULTI_RUN == 0 {
            if child_start + child_len == start && child_len + len < CHILD_MULTI_RUN {
                self.dirs[dir_idx].child_len = child_len + len;
                return;
            }
            let old_run = u32::try_from(self.child_runs.len()).expect("fewer than 4 billion runs");
            self.child_runs.push(ChildRun {
                start: child_start,
                len: child_len,
                next: NONE,
            });
            let new_run = old_run + 1;
            self.child_runs.push(ChildRun {
                start,
                len,
                next: old_run,
            });
            self.dirs[dir_idx].child_start = new_run;
            self.dirs[dir_idx].child_len = CHILD_MULTI_RUN;
            return;
        }
        let head = &mut self.child_runs[child_start as usize];
        if head.start + head.len == start {
            head.len += len;
            return;
        }
        let new_run = u32::try_from(self.child_runs.len()).expect("fewer than 4 billion runs");
        self.child_runs.push(ChildRun {
            start,
            len,
            next: child_start,
        });
        self.dirs[dir_idx].child_start = new_run;
    }

    fn alloc_link_node(&mut self, group: u32) -> u32 {
        let slot = self.vacant_link_node;
        if slot == NONE {
            let idx = u32::try_from(self.link_nodes.len()).expect("one link node per entry");
            self.link_nodes.push(LinkNode { group, next: NONE });
            idx
        } else {
            let vacant = &mut self.link_nodes[slot as usize];
            self.vacant_link_node = vacant.next;
            *vacant = LinkNode { group, next: NONE };
            slot
        }
    }

    fn free_link_node(&mut self, slot: u32) {
        self.link_nodes[slot as usize] = LinkNode {
            group: NONE,
            next: std::mem::replace(&mut self.vacant_link_node, slot),
        };
    }

    /// How many of the files inside `items` share their blocks with a path outside all of them,
    /// as hard links or full clones: deleting the items frees less than their size by those
    /// files. A path outside the scan counts too: a hard-linked file with more links than the
    /// scan saw paths, and a clone the scan saw at one path only, such as one of pnpm's store.
    pub fn shared_outside(&self, items: &[EntryId]) -> usize {
        let items: std::collections::HashSet<u32> = items
            .iter()
            .filter(|id| self.entry(**id).is_some())
            .map(|id| id.index)
            .collect();
        let inside = |mut index: u32| {
            while index != NONE {
                if items.contains(&index) {
                    return true;
                }
                index = self.nodes[index as usize].parent;
            }
            false
        };
        self.groups
            .iter()
            .filter(|group| group.first != NONE)
            .map(|group| {
                let mut path = group.first;
                let (mut seen, mut within) = (0, 0);
                while path != NONE {
                    seen += 1;
                    within += usize::from(inside(path));
                    let link_idx = self.nodes[path as usize].payload as usize;
                    path = self.link_nodes[link_idx].next;
                }
                let beyond_the_scan = if group.is_clone() {
                    seen == 1
                } else {
                    usize::from(group.links) > seen
                };
                if within < seen || beyond_the_scan {
                    within
                } else {
                    0
                }
            })
            .sum()
    }

    /// The rules of the latest scan or rescan, which name the tags. `None` when it ran without.
    pub fn rules(&self) -> Option<&RuleSet> {
        self.rules.as_deref()
    }

    /// Whether the entry or one of its ancestors is tagged with a rule.
    pub(crate) fn in_match(&self, id: EntryId) -> bool {
        let mut index = id.index;
        while index != NONE {
            let flags = self.flags[index as usize];
            if kind_of(flags) == Kind::Directory && flags & FLAG_EXTRA != 0 {
                return true;
            }
            index = self.nodes[index as usize].parent;
        }
        false
    }

    /// Tags a live directory that isn't tagged yet with a rule. Nothing below it may be tagged.
    pub(crate) fn tag(&mut self, id: EntryId, rule: RuleId) {
        let Some(entry) = self.entry(id) else {
            return;
        };
        if entry.kind() != Kind::Directory || entry.flags() & FLAG_EXTRA != 0 {
            return;
        }
        self.flags[id.index as usize] |= FLAG_EXTRA;
        self.dir_rules.insert(id.index, rule);
        // The walker tags a directory before its entries arrive; files already here may sit in
        // the list of largest files.
        if self.children(id).next().is_some() {
            self.top_valid = false;
        }
        self.matched.push(id);
    }

    pub(crate) fn set_rules(&mut self, rules: Option<Arc<RuleSet>>) {
        self.rules = rules;
    }

    /// Removes an entry and everything below it after a delete, and updates every ancestor. A
    /// hard-linked or cloned file counted here moves its sizes to one of its remaining paths. Returns
    /// `false` for the root and for removed entries.
    pub fn remove(&mut self, id: EntryId) -> bool {
        if id == self.root() || self.entry(id).is_none() {
            return false;
        }
        self.drop_subtree(id);
        true
    }

    /// Adds an entry below `parent` and adds its sizes to every ancestor. Directories start with
    /// their own allocation and grow as their children are inserted. Returns `None` when the
    /// parent was removed in the meantime.
    pub(crate) fn insert(&mut self, parent: EntryId, raw: &RawEntry) -> Option<EntryId> {
        self.insert_meta(parent, raw.name.as_bytes(), &raw.meta())
    }

    /// [`Tree::insert`] with the scanner's own metadata.
    pub(crate) fn insert_meta(
        &mut self,
        parent: EntryId,
        name: &[u8],
        meta: &Meta,
    ) -> Option<EntryId> {
        if self.entry(parent)?.kind() != Kind::Directory {
            return None;
        }
        let in_match = self.in_match(parent);
        let id = self.attach_entry(parent, name, meta, in_match, NONE, &mut Sizes::default());
        self.add_child_span(parent.index, id.index, 1);
        let own = self.sizes_at(id.index);
        self.propagate_ancestors(parent.index, own, 1, meta.modified);
        Some(id)
    }

    /// Adds one directory listing below `parent` and records in `walk` the entries to descend
    /// into, with their index in the listing. `in_match` says the parent is a reclaimable match
    /// or inside one. Returns `false` when the parent was removed.
    pub(crate) fn insert_listing(
        &mut self,
        parent: EntryId,
        listing: &Listing,
        in_match: bool,
        walk: &mut Vec<(EntryId, usize)>,
    ) -> bool {
        if !self
            .entry(parent)
            .is_some_and(|entry| entry.kind() == Kind::Directory)
        {
            return false;
        }
        let count = listing.len();
        if count == 0 {
            return true;
        }
        let first_new = u32::try_from(self.nodes.len()).expect("fewer than 4 billion entries");
        let mut delta_sizes = Sizes::default();
        let mut max_modified = 0u32;
        for (index, (name, meta)) in listing.iter().enumerate() {
            let id = self.attach_entry(parent, name, meta, in_match, first_new, &mut delta_sizes);
            if meta.modified > max_modified {
                max_modified = meta.modified;
            }
            let flags = self.flags[id.index as usize];
            if kind_of(flags) == Kind::Directory && state_of(flags) == State::Ok {
                walk.push((id, index));
            }
        }
        self.add_child_span(parent.index, first_new, count as u32);
        self.propagate_ancestors(parent.index, delta_sizes, count as u32, max_modified);
        true
    }

    /// Updates `parent` and every ancestor above it in one walk with the sizes, item count and
    /// newest modification time of a newly inserted entry or listing.
    fn propagate_ancestors(&mut self, parent: u32, sizes: Sizes, items: u32, modified: u32) {
        let mut ancestor = parent;
        while ancestor != NONE {
            let dir_idx = self.nodes[ancestor as usize].payload as usize;
            let dir = &mut self.dirs[dir_idx];
            dir.items += items;
            let disk = dir.disk + sizes.disk;
            let logical = dir.logical + sizes.logical;
            dir.disk = disk;
            dir.logical = logical;
            let node = &mut self.nodes[ancestor as usize];
            if modified > node.modified {
                node.modified = modified;
            }
            ancestor = node.parent;
        }
    }

    /// Re-reads an entry in place from `meta`, keeping its id: drops its children and resets it to
    /// its own sizes. Returns whether it is a directory to walk again. The root always is, any
    /// other mount point is not.
    pub(crate) fn reset(&mut self, id: EntryId, meta: &Meta) -> bool {
        if id == self.root() {
            self.clear();
            let own = self.account_local(id, meta, NONE, &mut Sizes::default());
            self.change_ancestors(id.index, own, true);
            return meta.kind == Kind::Directory;
        }
        self.top_valid = false;
        let old_kind = kind_of(self.flags[id.index as usize]);
        if old_kind == Kind::Directory {
            let children: Vec<EntryId> = self.children(id).collect();
            for child in children {
                self.drop_subtree(child);
            }
            let dir_idx = self.nodes[id.index as usize].payload as usize;
            let dir = &mut self.dirs[dir_idx];
            dir.child_start = 0;
            dir.child_len = 0;
            dir.items = 0;
        }
        self.unaccount(id);
        let state = self.state_of(meta);
        if old_kind == Kind::Directory && meta.kind != Kind::Directory {
            if self.flags[id.index as usize] & FLAG_EXTRA != 0 {
                self.flags[id.index as usize] &= !FLAG_EXTRA;
                self.dir_rules.remove(&id.index);
            }
            self.flags[id.index as usize] &= !FLAG_BIG;
            self.nodes[id.index as usize].payload = 0;
        } else if old_kind != Kind::Directory && meta.kind == Kind::Directory {
            let dir_idx = u32::try_from(self.dirs.len()).expect("fewer than 4 billion dirs");
            self.dirs.push(DirData::default());
            self.flags[id.index as usize] &= !(FLAG_BIG | FLAG_EXTRA);
            self.nodes[id.index as usize].payload = dir_idx;
        }
        set_kind_bits(&mut self.flags[id.index as usize], meta.kind);
        set_state_bits(&mut self.flags[id.index as usize], state);
        self.nodes[id.index as usize].modified = meta.modified;
        self.touch(id, meta.modified);
        let own = self.account_local(id, meta, NONE, &mut Sizes::default());
        self.change_ancestors(id.index, own, true);
        meta.kind == Kind::Directory && state == State::Ok
    }

    /// Empties the tree down to its root for a full rescan. Every other entry goes, with the room it
    /// took in the arena, and the next generation of ids starts, so the old ids resolve to `None`.
    fn clear(&mut self) {
        self.dirs[0] = DirData::default();
        self.dirs.truncate(1);
        self.child_runs.clear();
        self.nodes[0].modified = 0;
        self.nodes[0].payload = 0;
        self.nodes.truncate(1);
        self.flags[0] = make_flags(Kind::Directory, State::Ok);
        self.flags.truncate(1);
        self.names.keep_root();
        self.extra_sizes.clear();
        self.top = Default::default();
        self.top_valid = true;
        self.links.clear();
        self.groups.clear();
        self.vacant_group = NONE;
        self.link_nodes.clear();
        self.vacant_link_node = NONE;
        self.dir_rules.clear();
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
        set_state_bits(&mut self.flags[id.index as usize], State::Blocked);
        self.blocked += 1;
    }

    /// Ends a job: rebuilds the list of largest files if it went stale and returns spare capacity.
    pub(crate) fn shrink_to_fit(&mut self) {
        if !self.top_valid {
            self.top = [
                self.scan_largest(TOP_FILES, SizeMode::Disk),
                self.scan_largest(TOP_FILES, SizeMode::Logical),
            ];
            self.top_valid = true;
        }
        let flags = &self.flags;
        self.matched
            .retain(|id| flags[id.index as usize] & FLAG_REMOVED == 0);
        self.nodes.shrink_to_fit();
        self.flags.shrink_to_fit();
        self.dirs.shrink_to_fit();
        self.child_runs.shrink_to_fit();
        self.names.shrink_to_fit();
        self.extra_sizes.shrink_to_fit();
        self.groups.shrink_to_fit();
        self.link_nodes.shrink_to_fit();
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

    /// Pushes a fresh entry and sets its own sizes, accumulating any size contribution for the
    /// caller's ancestor walk into `delta_sizes`. `batch_start` is the first node index of the
    /// current unpropagated listing (or [`NONE`] for single-entry inserts).
    fn attach_entry(
        &mut self,
        parent: EntryId,
        name: &[u8],
        meta: &Meta,
        in_match: bool,
        batch_start: u32,
        delta_sizes: &mut Sizes,
    ) -> EntryId {
        let state = self.state_of(meta);
        let id = self.push_node(name, meta.kind, state, parent.index, meta.modified);
        if let Some(rule) = meta.rule
            && meta.kind == Kind::Directory
            && state == State::Ok
        {
            self.flags[id.index as usize] |= FLAG_EXTRA;
            self.dir_rules.insert(id.index, rule);
            self.matched.push(id);
        }
        let own = self.account_local(id, meta, batch_start, delta_sizes);
        delta_sizes.add(own);
        let flags = self.flags[id.index as usize];
        if !in_match && kind_of(flags) == Kind::File && state_of(flags) == State::Ok {
            self.offer_top(id.index, own);
        }
        id
    }

    fn push_node(
        &mut self,
        name: &[u8],
        kind: Kind,
        state: State,
        parent: u32,
        modified: u32,
    ) -> EntryId {
        let index = u32::try_from(self.nodes.len()).expect("fewer than 4 billion entries");
        let id = self.id_at(index);
        let name_start = self.names.add(name);
        let payload = if kind == Kind::Directory {
            let dir_idx = u32::try_from(self.dirs.len()).expect("fewer than 4 billion dirs");
            self.dirs.push(DirData::default());
            dir_idx
        } else {
            0
        };
        self.nodes.push(Node {
            modified,
            name_start,
            parent,
            payload,
        });
        self.flags.push(make_flags(kind, state));
        id
    }

    /// Raises the modification time of the ancestors of `id` to `modified`. Every directory's time
    /// is at least its children's, so the walk stops at the first ancestor that is newer.
    fn touch(&mut self, id: EntryId, modified: u32) {
        let mut parent = self.nodes[id.index as usize].parent;
        while parent != NONE {
            let node = &mut self.nodes[parent as usize];
            if node.modified >= modified {
                break;
            }
            node.modified = modified;
            parent = node.parent;
        }
    }

    /// Gives a fresh entry its own sizes from `meta`, joining a group if it is a full clone or has
    /// more than one link, without walking ancestors. Returns the size contribution the caller
    /// must add to ancestors.
    fn account_local(
        &mut self,
        id: EntryId,
        meta: &Meta,
        batch_start: u32,
        batch_delta: &mut Sizes,
    ) -> Sizes {
        let flags = self.flags[id.index as usize];
        if state_of(flags) != State::Ok {
            return Sizes::default();
        }
        let kind = kind_of(flags);
        let own = Sizes {
            disk: meta.disk,
            logical: if kind == Kind::Directory {
                0
            } else {
                meta.logical
            },
        };
        let key = match meta.clone {
            _ if kind == Kind::Directory => None,
            Some(clone) => Some(FileKey {
                id: clone,
                clone: true,
            }),
            None if meta.nlink > 1 => Some(FileKey {
                id: meta.ino,
                clone: false,
            }),
            None => None,
        };
        let links = u16::try_from(meta.nlink).unwrap_or(u16::MAX);
        if let Some(key) = key {
            if self.join(
                id,
                kind,
                key,
                own,
                if key.clone { 0 } else { links },
                batch_start,
                batch_delta,
            ) {
                return Sizes::default();
            }
            return own;
        }
        self.set_own_sizes(id.index, own);
        own
    }

    /// Adds `id` to the paths of `key`. Returns `true` when another path counts the file, and `id`
    /// became [`State::Linked`] or [`State::Cloned`] with no sizes of its own.
    #[allow(clippy::too_many_arguments)]
    fn join(
        &mut self,
        id: EntryId,
        kind: Kind,
        key: FileKey,
        own: Sizes,
        links: u16,
        batch_start: u32,
        batch_delta: &mut Sizes,
    ) -> bool {
        let groups = &self.groups;
        let slot = match self
            .links
            .get(key.hash(), |slot| groups[slot as usize].key() == key)
        {
            Some(slot) => slot,
            None => {
                let mut group_flags = if key.clone { GROUP_FLAG_CLONE } else { 0 };
                let size_payload = if fits_compact_size(kind, own) {
                    if kind != Kind::File {
                        group_flags |= GROUP_FLAG_ZERO_DISK;
                    }
                    own.logical as u32
                } else {
                    let extra =
                        u32::try_from(self.extra_sizes.len()).expect("fewer than 4 billion sizes");
                    self.extra_sizes.push(own);
                    group_flags |= GROUP_FLAG_BIG;
                    extra
                };
                let group = LinkGroup {
                    id: key.id,
                    first: id.index,
                    last_or_next_vacant: id.index,
                    size_payload,
                    links,
                    flags: group_flags,
                };
                let slot = self.vacant_group;
                let slot = if slot == NONE {
                    let slot =
                        u32::try_from(self.groups.len()).expect("one group per entry at most");
                    self.groups.push(group);
                    slot
                } else {
                    let vacant = &mut self.groups[slot as usize];
                    self.vacant_group = vacant.last_or_next_vacant;
                    *vacant = group;
                    slot
                };
                let groups = &self.groups;
                // A new key: no member matches it.
                self.links.insert(
                    slot,
                    key.hash(),
                    |_| false,
                    |slot| groups[slot as usize].key().hash(),
                );
                let link_idx = self.alloc_link_node(slot);
                self.nodes[id.index as usize].payload = link_idx;
                self.flags[id.index as usize] |= FLAG_EXTRA;
                return false;
            }
        };
        let group = &mut self.groups[slot as usize];
        let last = std::mem::replace(&mut group.last_or_next_vacant, id.index);
        let first = group.first;
        let last_link = self.nodes[last as usize].payload as usize;
        self.link_nodes[last_link].next = id.index;
        let link_idx = self.alloc_link_node(slot);
        self.nodes[id.index as usize].payload = link_idx;
        let flags = &mut self.flags[id.index as usize];
        *flags |= FLAG_EXTRA;
        set_state_bits(
            flags,
            if key.clone {
                State::Cloned
            } else {
                State::Linked
            },
        );
        let old = self.group_sizes(slot);
        if old != own {
            self.top_valid = false;
            self.set_group_sizes(slot, kind, own);
            if batch_start != NONE && first >= batch_start {
                batch_delta.sub(old);
                batch_delta.add(own);
            } else {
                self.change_ancestors(first, old, false);
                self.change_ancestors(first, own, true);
            }
        }
        true
    }

    /// Takes an entry's own sizes back out of it and its ancestors, as if it had none. The entry
    /// must have no children. A counted link or clone hands its sizes to another path.
    fn unaccount(&mut self, id: EntryId) {
        let own = self.sizes_at(id.index);
        self.change_ancestors(id.index, own, false);
        let flags = self.flags[id.index as usize];
        if kind_of(flags) != Kind::Directory && flags & FLAG_EXTRA != 0 {
            self.leave_link_group(id);
        } else {
            self.set_own_sizes(id.index, Sizes::default());
        }
        let flags = &mut self.flags[id.index as usize];
        if state_of(*flags) == State::Blocked {
            self.blocked -= 1;
        }
        set_state_bits(flags, State::Ok);
    }

    /// Removes `id` from its group of links or clones. If it was the counted path, the first remaining
    /// path that isn't removed becomes counted and gets the sizes.
    fn leave_link_group(&mut self, id: EntryId) {
        let flags = self.flags[id.index as usize];
        if kind_of(flags) == Kind::Directory || flags & FLAG_EXTRA == 0 {
            return;
        }
        self.flags[id.index as usize] &= !FLAG_EXTRA;
        let link_idx = std::mem::replace(&mut self.nodes[id.index as usize].payload, 0);
        let slot = self.link_nodes[link_idx as usize].group;
        let mut next = self.link_nodes[link_idx as usize].next;
        self.free_link_node(link_idx);

        let group = &mut self.groups[slot as usize];
        if group.first != id.index {
            let mut previous = group.first;
            loop {
                let prev_link = self.nodes[previous as usize].payload as usize;
                let candidate = self.link_nodes[prev_link].next;
                if candidate == id.index {
                    self.link_nodes[prev_link].next = next;
                    break;
                }
                previous = candidate;
            }
            if next == NONE {
                self.groups[slot as usize].last_or_next_vacant = previous;
            }
            return;
        }
        // A subtree removal marks all its paths before accounting for any of them.
        while next != NONE && self.flags[next as usize] & FLAG_REMOVED != 0 {
            self.flags[next as usize] &= !FLAG_EXTRA;
            let removed_link = std::mem::replace(&mut self.nodes[next as usize].payload, 0);
            next = self.link_nodes[removed_link as usize].next;
            self.free_link_node(removed_link);
        }
        self.groups[slot as usize].first = next;
        if next == NONE {
            let key = self.groups[slot as usize].key();
            let groups = &self.groups;
            self.links.remove(
                key.hash(),
                |slot| groups[slot as usize].key() == key,
                |slot| groups[slot as usize].key().hash(),
            );
            let group = &mut self.groups[slot as usize];
            group.last_or_next_vacant = std::mem::replace(&mut self.vacant_group, slot);
            return;
        }
        set_state_bits(&mut self.flags[next as usize], State::Ok);
        self.top_valid = false;
        let sizes = self.group_sizes(slot);
        self.change_ancestors(next, sizes, true);
    }

    /// Subtracts a subtree from its ancestors and marks it removed.
    fn drop_subtree(&mut self, top: EntryId) {
        self.top_valid = false;
        let (sizes, items) = (self.sizes_at(top.index), self.items_at(top.index) + 1);
        self.change_ancestors(top.index, sizes, false);
        let mut ancestor = self.nodes[top.index as usize].parent;
        while ancestor != NONE {
            let dir_idx = self.nodes[ancestor as usize].payload as usize;
            self.dirs[dir_idx].items -= items;
            ancestor = self.nodes[ancestor as usize].parent;
        }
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
            let flags = &mut self.flags[id.index as usize];
            *flags |= FLAG_REMOVED;
            if state_of(*flags) == State::Blocked {
                self.blocked -= 1;
            }
            if kind_of(*flags) == Kind::Directory && *flags & FLAG_EXTRA != 0 {
                self.dir_rules.remove(&id.index);
            }
        }
        for id in &subtree {
            self.leave_link_group(*id);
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
        let lengths = |tree: &Tree| (tree.nodes.len(), tree.names.total_bytes());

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
        assert_eq!(std::mem::size_of::<Node>(), 16);
        assert_eq!(std::mem::size_of::<DirData>(), 28);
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
    fn full_clones_count_once_and_move_on_remove() {
        let mut tree = TreeBuilder::new("/r")
            .clone_file("x/one", 4096, 4000, 9)
            .clone_file("y/two", 4096, 4000, 9)
            .clone_file("y/other", 4096, 4000, 10)
            .build();
        assert_eq!(tree.totals().disk, 8192);
        let two = find(&tree, "y/two");
        assert_eq!(tree.entry(two).unwrap().state(), State::Cloned);
        assert_eq!(tree.entry(two).unwrap().size(SizeMode::Disk), 0);
        assert_consistent(&tree);

        assert!(tree.remove(find(&tree, "x")));
        assert_eq!(tree.entry(two).unwrap().state(), State::Ok);
        assert_eq!(tree.totals().disk, 8192);
        assert_consistent(&tree);
    }

    #[test]
    fn largest_files_skip_matches_and_shared_paths() {
        let mut tree = TreeBuilder::new("/r")
            .file("a/big", 900, 900)
            .file("a/small", 10, 10)
            .file("b/mid", 500, 500)
            .hard_link("c/one", 700, 700, 3)
            .hard_link("c/two", 700, 700, 3)
            .file("d/huge", 5_000, 5_000)
            .build();
        let d = find(&tree, "d");
        tree.tag(d, RuleId(NonZeroU16::MIN));
        let names = |tree: &Tree, limit| {
            tree.largest_files(limit, SizeMode::Disk)
                .into_iter()
                .map(|id| tree.entry(id).unwrap().name().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&tree, 3), ["big", "one", "mid"]);
        assert_eq!(names(&tree, 10), ["big", "one", "mid", "small"]);
    }

    #[test]
    fn repeated_names_are_stored_once_and_long_ones_survive() {
        let long = "n".repeat(300);
        let tree = TreeBuilder::new("/r")
            .file("a/index.js", 1, 1)
            .file("b/index.js", 1, 1)
            .file(format!("a/{long}"), 1, 1)
            .build();
        let (a, b) = (find(&tree, "a/index.js"), find(&tree, "b/index.js"));
        assert_eq!(
            tree.nodes[a.index as usize].name_start,
            tree.nodes[b.index as usize].name_start
        );
        assert_eq!(tree.entry(b).unwrap().name(), "index.js");
        assert_eq!(
            tree.entry(find(&tree, &format!("a/{long}")))
                .unwrap()
                .name(),
            long.as_str()
        );
        assert_eq!(tree.entry(tree.root()).unwrap().name(), "/r");
    }

    #[test]
    fn sizes_past_48_bits_stay_exact() {
        let huge = 1u64 << 50;
        let mut tree = TreeBuilder::new("/r")
            .file("a/sparse", 4096, huge)
            .file("a/sparse2", 4096, huge)
            .file("b/small", 10, 10)
            .build();
        assert_eq!(tree.totals().logical, 2 * huge + 10);
        assert_eq!(
            tree.entry(find(&tree, "a")).unwrap().sizes().logical,
            2 * huge
        );
        assert!(tree.remove(find(&tree, "a")));
        assert_eq!(
            tree.totals(),
            Sizes {
                disk: 10,
                logical: 10
            }
        );
        assert_consistent(&tree);
    }

    #[test]
    fn compact_and_extra_file_sizes_stay_exact() {
        let tree = TreeBuilder::new("/r")
            .file("empty", 0, 0)
            .file("exact_block", 4096, 4096)
            .file("normal", 8192, 5000)
            .file("compressed", 4096, 12_000)
            .file("big", 1u64 << 33, 1u64 << 33)
            .symlink("sym", 12)
            .build();
        assert_eq!(
            tree.extra_sizes.len(),
            2,
            "only compressed and big overflow"
        );
        assert_eq!(
            tree.entry(find(&tree, "empty")).unwrap().sizes(),
            Sizes {
                disk: 0,
                logical: 0
            }
        );
        assert_eq!(
            tree.entry(find(&tree, "normal")).unwrap().sizes(),
            Sizes {
                disk: 8192,
                logical: 5000
            }
        );
        assert_eq!(
            tree.entry(find(&tree, "compressed")).unwrap().sizes(),
            Sizes {
                disk: 4096,
                logical: 12_000
            }
        );
        assert_eq!(
            tree.entry(find(&tree, "big")).unwrap().sizes(),
            Sizes {
                disk: 1u64 << 33,
                logical: 1u64 << 33
            }
        );
        assert_eq!(
            tree.entry(find(&tree, "sym")).unwrap().sizes(),
            Sizes {
                disk: 0,
                logical: 12
            }
        );
        assert_consistent(&tree);
    }

    #[test]
    fn the_kept_largest_files_match_a_full_pass() {
        let mut builder = TreeBuilder::new("/r");
        for n in 0..50u64 {
            builder = builder.file(format!("d{}/f{n}", n % 7), n * 100 + 1, n);
        }
        let mut tree = builder.build();
        let pass = |tree: &Tree, mode| {
            let mut files: Vec<_> = tree
                .scan_largest(10, mode)
                .into_iter()
                .map(|r| r.0.1)
                .collect();
            files.sort_by_key(|index| std::cmp::Reverse(tree.sizes_at(*index).get(mode)));
            files
                .into_iter()
                .map(|index| tree.id_at(index))
                .collect::<Vec<_>>()
        };
        assert!(tree.top_valid);
        for mode in [SizeMode::Disk, SizeMode::Logical] {
            assert_eq!(tree.largest_files(10, mode), pass(&tree, mode));
        }
        assert!(tree.remove(find(&tree, "d0")));
        assert!(!tree.top_valid);
        assert_eq!(
            tree.largest_files(10, SizeMode::Disk),
            pass(&tree, SizeMode::Disk)
        );
        tree.shrink_to_fit();
        assert!(tree.top_valid);
        assert_eq!(
            tree.largest_files(10, SizeMode::Disk),
            pass(&tree, SizeMode::Disk)
        );
    }

    #[test]
    fn shared_outside_counts_files_whose_twin_is_kept() {
        let tree = TreeBuilder::new("/r")
            .hard_link("x/one", 10, 10, 3)
            .hard_link("y/two", 10, 10, 3)
            .clone_file("x/a", 10, 10, 9)
            .clone_file("x/b", 10, 10, 9)
            .build();
        let (x, y) = (find(&tree, "x"), find(&tree, "y"));
        assert_eq!(tree.shared_outside(&[x]), 1);
        assert_eq!(tree.shared_outside(&[x, y]), 0);
        assert_eq!(tree.shared_outside(&[find(&tree, "x/a")]), 1);
    }

    #[test]
    fn shared_outside_counts_a_file_whose_twin_is_outside_the_scan() {
        let tree = TreeBuilder::new("/r")
            .hard_link("x/one", 10, 10, 3)
            .clone_file("x/a", 10, 10, 9)
            .file("x/plain", 10, 10)
            .build();
        assert_eq!(tree.shared_outside(&[find(&tree, "x")]), 2);
        assert_eq!(tree.shared_outside(&[find(&tree, "x/plain")]), 0);
        // Two of three links in the scan: the third keeps the blocks.
        let tree = TreeBuilder::new("/r")
            .links("x/one", 10, 10, 3, 3)
            .links("x/two", 10, 10, 3, 3)
            .build();
        assert_eq!(tree.shared_outside(&[find(&tree, "x")]), 2);
        assert_eq!(std::mem::size_of::<LinkGroup>(), 24);
    }

    #[test]
    fn a_removed_single_clone_leaves_the_next_path_counted() {
        let mut tree = TreeBuilder::new("/r")
            .clone_file("x/one", 4096, 4000, 9)
            .file("y/other", 10, 10)
            .build();
        assert!(tree.remove(find(&tree, "x")));
        let y = find(&tree, "y");
        let meta = Meta {
            kind: Kind::File,
            state: State::Ok,
            nlink: 1,
            dev: 1,
            ino: 77,
            disk: 4096,
            logical: 4000,
            modified: 0,
            clone: Some(9),
            rule: None,
        };
        let two = tree.insert_meta(y, b"two", &meta).unwrap();
        assert_eq!(tree.entry(two).unwrap().state(), State::Ok);
        assert_eq!(tree.totals().disk, 4106);
        assert_consistent(&tree);
    }

    #[test]
    fn directories_carry_the_newest_time_below_them() {
        let at = |secs| UNIX_EPOCH + Duration::from_secs(secs);
        let tree = TreeBuilder::new("/r")
            .dated_file("a/old", 1, 1, at(1_000))
            .dated_file("a/b/new", 1, 1, at(5_000))
            .dated_file("c/mid", 1, 1, at(3_000))
            .build();
        let modified = |path| tree.entry(find(&tree, path)).unwrap().modified();
        assert_eq!(modified("a"), Some(at(5_000)));
        assert_eq!(modified("a/b"), Some(at(5_000)));
        assert_eq!(modified("c"), Some(at(3_000)));
        assert_eq!(tree.entry(tree.root()).unwrap().modified(), Some(at(5_000)));
        assert_eq!(
            TreeBuilder::new("/r")
                .file("f", 1, 1)
                .build()
                .entry(tree.root())
                .unwrap()
                .modified(),
            None
        );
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
        assert!(tree.links.is_empty());
        assert_consistent(&tree);
    }

    #[test]
    fn removing_clone_paths_preserves_the_order_of_survivors() {
        let mut tree = TreeBuilder::new("/r")
            .dir("x/a")
            .clone_file("x/b/one", 4096, 4000, 9)
            .clone_file("x/a/two", 4096, 4000, 9)
            .clone_file("y/three", 4096, 4000, 9)
            .clone_file("z/four", 4096, 4000, 9)
            .clone_file("z/five", 4096, 4000, 9)
            .build();
        let four = find(&tree, "z/four");
        let five = find(&tree, "z/five");
        assert!(tree.remove(four));
        let meta = Meta {
            kind: Kind::File,
            state: State::Ok,
            nlink: 1,
            dev: 1,
            ino: 77,
            disk: 4096,
            logical: 4000,
            modified: 0,
            clone: Some(9),
            rule: None,
        };
        // Rescanning the tail detaches it and then appends it to the same group.
        assert!(!tree.reset(five, &meta));
        assert!(tree.remove(find(&tree, "x")));
        let three = find(&tree, "y/three");
        assert_eq!(tree.entry(three).unwrap().state(), State::Ok);
        assert_eq!(tree.entry(five).unwrap().state(), State::Cloned);
        assert_eq!(tree.shared_outside(&[three]), 1);
        assert!(tree.remove(three));
        assert_eq!(tree.entry(five).unwrap().state(), State::Ok);
        assert_eq!(
            tree.totals(),
            Sizes {
                disk: 4096,
                logical: 4000
            }
        );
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
