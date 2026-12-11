//! The parallel walker. Worker threads share one stack of directories to read, read each with
//! `getattrlistbulk` and insert its entries under the tree's write lock, one directory (or one
//! chunk of a very large directory) per lock. The job thread meanwhile sends throttled progress.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError, RwLock};
use std::thread::{self, Thread};
use std::time::Instant;

use crate::attr::{self, BulkReader, Listing};
use crate::rules::{CACHE_TAG, CACHE_TAG_SIGNATURE, RuleSet};
use crate::scan::{Outcome, PROGRESS_INTERVAL, ScanOptions, read, write};
use crate::tree::{EntryId, Kind, State, Tree};
use crate::volume::{self, Volume};

/// Directory readers per job. On the reference machine 8 read a home folder 4 to 5 times faster
/// than 1, and 12, 16 or 24 were no faster.
const MAX_WORKERS: usize = 8;
/// A directory with more entries than this is inserted in chunks, so its rows appear while it
/// is read.
const CHUNK: usize = 4096;
/// Maximum open directory descriptors held along one worker's local depth-first stack. Keeps
/// total descriptors well under macOS's 256 default soft limit (`8 * 17 = 136`).
const MAX_LOCAL_FD_DEPTH: usize = 16;
/// Share subdirectories onto the global queue whenever fewer than this many items are queued or
/// any worker is idle.
const SHARE_TARGET: usize = 32;

/// Re-reads `target` and everything below it into the tree. A directory is emptied first and
/// fills again batch by batch. Rescanning the root also re-reads the volume figures.
pub(crate) fn rescan(
    tree: &RwLock<Tree>,
    target: EntryId,
    options: &ScanOptions,
    cancelled: &(dyn Fn() -> bool + Sync),
    progress: &mut dyn FnMut(),
) -> Outcome {
    let (path, root) = {
        let tree = read(tree);
        (tree.path(target), tree.root())
    };
    let Some(path) = path else {
        return Outcome::Finished;
    };
    let meta = match attr::stat(&path, target == root) {
        Ok(meta) => meta,
        Err(error) => {
            if error.kind() == io::ErrorKind::NotFound && write(tree).remove(target) {
                progress();
            }
            return Outcome::Finished;
        }
    };
    let (walk_on, in_match) = {
        let mut tree = write(tree);
        if tree.entry(target).is_none() {
            return Outcome::Finished;
        }
        tree.set_rules(options.rules.clone());
        (tree.reset(target, &meta), tree.in_match(target))
    };
    if !walk_on {
        progress();
        return Outcome::Finished;
    }
    let skip_volumes = read(tree).entry(root).is_some_and(|e| e.name() == "/");
    let walk = Walk {
        tree,
        options,
        cancelled,
        root,
        system: skip_volumes.then(|| Path::new("/System")),
        queue: Mutex::new(Queue {
            stack: vec![Work {
                dir: target,
                path: path.clone(),
                in_match,
            }],
            active: 0,
            waiting: 0,
            stop: false,
        }),
        queued: AtomicUsize::new(1),
        waiting: AtomicUsize::new(0),
        ready: Condvar::new(),
        visited: volume::has_directory_links(&path)
            .then(|| Mutex::new(HashSet::from([(meta.dev, meta.ino)]))),
        dirty: AtomicBool::new(false),
        job_waiting: AtomicBool::new(false),
        running: AtomicUsize::new(0),
        job_thread: thread::current(),
    };
    walk.run(target == root, &path, progress);
    if cancelled() {
        Outcome::Cancelled
    } else {
        Outcome::Finished
    }
}

struct Work {
    dir: EntryId,
    path: PathBuf,
    /// The directory is a rule's match or inside one, so its entries are not matched.
    in_match: bool,
}

struct Queue {
    /// Directories waiting to be read. Taken last in, first out, which keeps the number of
    /// waiting paths small.
    stack: Vec<Work>,
    /// Directories being read.
    active: usize,
    /// Workers currently waiting on `ready`.
    waiting: usize,
    stop: bool,
}

/// Reusable per-worker buffers for bulk reads and local depth-first traversal.
struct WorkerBufs {
    reader: BulkReader,
    listing: Listing,
    walk: Vec<(EntryId, usize)>,
    sub_names: Vec<u8>,
    sub_dirs: Vec<(EntryId, usize, usize, bool)>,
}

impl WorkerBufs {
    fn new() -> WorkerBufs {
        WorkerBufs {
            reader: BulkReader::new(),
            listing: Listing::default(),
            walk: Vec::new(),
            sub_names: Vec::new(),
            sub_dirs: Vec::new(),
        }
    }
}

struct Walk<'a> {
    tree: &'a RwLock<Tree>,
    options: &'a ScanOptions,
    cancelled: &'a (dyn Fn() -> bool + Sync),
    root: EntryId,
    /// `/System` when the scan's root is `/`: its `Volumes` holds the other volumes of the
    /// system, among them the data volume that `/` already reaches through firmlinks.
    system: Option<&'a Path>,
    queue: Mutex<Queue>,
    /// Approximate length of `queue.stack`, checked without locking before sharing local subdirs.
    queued: AtomicUsize,
    /// Approximate `queue.waiting`, checked without locking before sharing local subdirs.
    waiting: AtomicUsize,
    ready: Condvar,
    /// Directories read in this job by device and inode, so each is read once. `None` on APFS,
    /// which reaches no directory twice: about 40 bytes a directory saved.
    visited: Option<Mutex<HashSet<(u64, u64)>>>,
    /// The tree changed since the last progress event.
    dirty: AtomicBool,
    /// The job thread is parked waiting for the next change, not throttling.
    job_waiting: AtomicBool,
    running: AtomicUsize,
    job_thread: Thread,
}

impl Walk<'_> {
    /// Runs the workers, sending progress on this thread until they are done.
    fn run(&self, volume_root: bool, path: &Path, progress: &mut dyn FnMut()) {
        let workers = thread::available_parallelism().map_or(4, |n| n.get().min(MAX_WORKERS));
        thread::scope(|scope| {
            // Joined by hand: the scope alone waits for the closures, not for the threads to exit.
            let mut threads = Vec::with_capacity(workers + 1);
            for _ in 0..workers {
                self.running.fetch_add(1, Ordering::AcqRel);
                match thread::Builder::new()
                    .name("compactor-walk".into())
                    .spawn_scoped(scope, || self.work())
                {
                    Ok(thread) => threads.push(thread),
                    Err(_) => {
                        self.running.fetch_sub(1, Ordering::AcqRel);
                    }
                }
            }
            if threads.is_empty() {
                self.running.fetch_add(1, Ordering::AcqRel);
                self.work();
            }
            if volume_root {
                // Reading what macOS can purge takes about 100 ms. It runs beside the walk.
                threads.push(scope.spawn(|| {
                    let volume = Volume::of(path).ok();
                    let volume_root = volume.as_ref().is_some_and(|volume| {
                        std::fs::canonicalize(path).is_ok_and(|root| root == volume.mount_point)
                    });
                    write(self.tree).set_volume(volume, volume_root);
                    self.changed();
                }));
            }
            let mut last = None::<Instant>;
            while self.running.load(Ordering::Acquire) > 0 {
                let since = last.map_or(PROGRESS_INTERVAL, |last| last.elapsed());
                if since < PROGRESS_INTERVAL {
                    thread::park_timeout(PROGRESS_INTERVAL - since);
                } else if self.dirty.swap(false, Ordering::AcqRel) {
                    progress();
                    last = Some(Instant::now());
                } else {
                    self.job_waiting.store(true, Ordering::Release);
                    if !self.dirty.load(Ordering::Acquire)
                        && self.running.load(Ordering::Acquire) > 0
                    {
                        thread::park_timeout(PROGRESS_INTERVAL);
                    }
                    self.job_waiting.store(false, Ordering::Relaxed);
                }
            }
            for thread in threads {
                // A panicking worker leaves the tree consistent per batch, like a cancel.
                let _ = thread.join();
            }
        });
    }

    fn work(&self) {
        attr::disable_dataless_materialization();
        let mut bufs = WorkerBufs::new();
        while let Some(mut work) = self.next() {
            match attr::open_dir(&work.path, work.dir == self.root) {
                Ok(fd) => {
                    self.walk_open(fd, work.dir, &mut work.path, work.in_match, 0, &mut bufs);
                }
                Err(error) => {
                    self.handle_read_error(work.dir, &work.path, work.in_match, error, &mut bufs);
                }
            }
            let mut queue = lock(&self.queue);
            queue.active -= 1;
            if queue.active == 0 && queue.stack.is_empty() {
                self.ready.notify_all();
            }
        }
        self.running.fetch_sub(1, Ordering::AcqRel);
        self.job_thread.unpark();
    }

    /// The next directory to read, or `None` once the walk is done or cancelled.
    fn next(&self) -> Option<Work> {
        let mut queue = lock(&self.queue);
        loop {
            if !queue.stop && (self.cancelled)() {
                queue.stop = true;
                self.ready.notify_all();
            }
            if queue.stop {
                return None;
            }
            if let Some(work) = queue.stack.pop() {
                self.queued.store(queue.stack.len(), Ordering::Relaxed);
                queue.active += 1;
                return Some(work);
            }
            if queue.active == 0 {
                queue.stop = true;
                self.ready.notify_all();
                return None;
            }
            queue.waiting += 1;
            self.waiting.store(queue.waiting, Ordering::Relaxed);
            queue = self
                .ready
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
            queue.waiting -= 1;
            self.waiting.store(queue.waiting, Ordering::Relaxed);
        }
    }

    /// Reads an already-open directory and descends locally via relative `openat` while sharing
    /// work onto the global queue whenever other workers could run dry.
    fn walk_open(
        &self,
        fd: OwnedFd,
        dir: EntryId,
        path: &mut PathBuf,
        in_match: bool,
        depth: usize,
        bufs: &mut WorkerBufs,
    ) {
        let base_dirs = bufs.sub_dirs.len();
        let base_names = bufs.sub_names.len();
        let mut inserted = false;
        let mut read_error = None;
        bufs.listing.clear();
        while !(self.cancelled)() {
            match bufs.reader.fill(fd.as_fd(), &mut bufs.listing) {
                Ok(0) => break,
                Ok(_) if bufs.listing.len() < CHUNK => {}
                Ok(_) => {
                    if !self.insert_local(dir, path, in_match, Some(fd.as_fd()), inserted, bufs) {
                        bufs.sub_dirs.truncate(base_dirs);
                        bufs.sub_names.truncate(base_names);
                        return;
                    }
                    inserted = true;
                    bufs.listing.clear();
                }
                // A directory that fails partway keeps the chunks already inserted.
                Err(_) if inserted => break,
                Err(error) => {
                    read_error = Some(error);
                    break;
                }
            }
        }
        if let Some(error) = read_error {
            drop(fd);
            bufs.sub_dirs.truncate(base_dirs);
            bufs.sub_names.truncate(base_names);
            self.handle_read_error(dir, path, in_match, error, bufs);
            return;
        }
        if !self.insert_local(dir, path, in_match, Some(fd.as_fd()), inserted, bufs) {
            bufs.sub_dirs.truncate(base_dirs);
            bufs.sub_names.truncate(base_names);
            return;
        }

        let count = bufs.sub_dirs.len() - base_dirs;
        if count == 0 || (self.cancelled)() {
            bufs.sub_dirs.truncate(base_dirs);
            bufs.sub_names.truncate(base_names);
            return;
        }

        // Push all subdirectories to the global queue once the per-worker fd depth limit is hit,
        // or share half when other workers are idle or the global queue is low.
        let share = if depth >= MAX_LOCAL_FD_DEPTH {
            count
        } else if count > 1
            && (self.waiting.load(Ordering::Relaxed) > 0
                || self.queued.load(Ordering::Relaxed) < SHARE_TARGET)
        {
            count / 2
        } else {
            0
        };

        if share > 0 {
            self.enqueue_range(path, bufs, base_dirs..base_dirs + share);
        }

        let local_start = base_dirs + share;
        for index in local_start..bufs.sub_dirs.len() {
            if (self.cancelled)() {
                break;
            }
            let (child_dir, name_start, name_len, child_in_match) = bufs.sub_dirs[index];
            let name_end = name_start + name_len;
            match attr::open_dir_at(fd.as_fd(), &bufs.sub_names[name_start..name_end]) {
                Ok(child_fd) => {
                    path.push(OsStr::from_bytes(&bufs.sub_names[name_start..name_end]));
                    self.walk_open(child_fd, child_dir, path, child_in_match, depth + 1, bufs);
                    path.pop();
                }
                Err(error) if matches!(error.raw_os_error(), Some(libc::EMFILE | libc::ENFILE)) => {
                    // Out of descriptors: spill this and remaining siblings to the global queue
                    // so `fd` closes when this frame returns.
                    self.enqueue_range(path, bufs, index..bufs.sub_dirs.len());
                    break;
                }
                Err(error) => {
                    path.push(OsStr::from_bytes(&bufs.sub_names[name_start..name_end]));
                    self.handle_read_error(child_dir, path, child_in_match, error, bufs);
                    path.pop();
                }
            }
        }

        bufs.sub_dirs.truncate(base_dirs);
        bufs.sub_names.truncate(base_names);
    }

    fn enqueue_range(&self, parent_path: &Path, bufs: &WorkerBufs, range: std::ops::Range<usize>) {
        if range.is_empty() {
            return;
        }
        let pushed = range.len();
        let mut queue = lock(&self.queue);
        queue.stack.reserve(pushed);
        for index in range {
            let (dir, name_start, name_len, in_match) = bufs.sub_dirs[index];
            let name = &bufs.sub_names[name_start..name_start + name_len];
            queue.stack.push(Work {
                dir,
                path: parent_path.join(OsStr::from_bytes(name)),
                in_match,
            });
        }
        self.queued.store(queue.stack.len(), Ordering::Relaxed);
        let waiting = queue.waiting;
        drop(queue);
        if waiting > 0 {
            if pushed == 1 {
                self.ready.notify_one();
            } else {
                self.ready.notify_all();
            }
        }
    }

    fn handle_read_error(
        &self,
        dir: EntryId,
        path: &Path,
        in_match: bool,
        error: io::Error,
        bufs: &mut WorkerBufs,
    ) {
        if error.kind() == io::ErrorKind::NotFound {
            write(self.tree).remove(dir);
            self.changed();
            return;
        }
        // A cloud-only (dataless) directory is not downloaded or descended. It stays in the tree
        // as an empty directory with its local allocation on disk and does not count as blocked.
        if error.raw_os_error() == Some(libc::EDEADLK) {
            return;
        }
        if let Some(other) = &self.options.blocked_dirs
            && let Ok(entries) = other.read_dir(path)
        {
            bufs.listing.clear();
            for raw in &entries {
                if bufs.listing.push(raw.name.as_bytes(), raw.meta()).is_err() {
                    break;
                }
            }
            let base_dirs = bufs.sub_dirs.len();
            let base_names = bufs.sub_names.len();
            if self.insert_local(dir, path, in_match, None, false, bufs) {
                self.enqueue_range(path, bufs, base_dirs..bufs.sub_dirs.len());
            }
            bufs.sub_dirs.truncate(base_dirs);
            bufs.sub_names.truncate(base_names);
            return;
        }
        write(self.tree).mark_blocked(dir);
        self.changed();
    }

    /// Inserts `bufs.listing` below `dir`, tags matched directories and appends subdirectories to
    /// `bufs.sub_dirs` / `bufs.sub_names`. Returns `false` when `dir` was removed meanwhile.
    fn insert_local(
        &self,
        dir: EntryId,
        path: &Path,
        in_match: bool,
        dir_fd: Option<BorrowedFd<'_>>,
        chunked: bool,
        bufs: &mut WorkerBufs,
    ) -> bool {
        if bufs.listing.is_empty() {
            return true;
        }
        let skip_volumes = self.system == Some(path);
        {
            let mut visited = self.visited.as_ref().map(lock);
            for (name, meta) in bufs.listing.iter_mut() {
                if meta.kind != Kind::Directory || meta.state != State::Ok {
                    continue;
                }
                if skip_volumes && name == b"Volumes" {
                    meta.state = State::OtherVolume;
                } else if let Some(visited) = &mut visited
                    && !visited.insert((meta.dev, meta.ino))
                {
                    meta.state = State::Linked;
                }
            }
        }
        let in_match = in_match || self.cache_tagged(dir, path, dir_fd, &bufs.listing, chunked);
        if !in_match && let Some(rules) = &self.options.rules {
            self.match_rules(rules, dir, path, &mut bufs.listing, chunked);
        }
        bufs.walk.clear();
        if !write(self.tree).insert_listing(dir, &bufs.listing, in_match, &mut bufs.walk) {
            return false;
        }
        self.changed();
        for &(child_dir, index) in &bufs.walk {
            let (name, meta) = bufs.listing.get(index);
            let name_start = bufs.sub_names.len();
            bufs.sub_names.extend_from_slice(name);
            bufs.sub_dirs.push((
                child_dir,
                name_start,
                name.len(),
                in_match || meta.rule.is_some(),
            ));
        }
        true
    }

    /// Whether the directory being read is tagged as a cache: it isn't the root, holds a valid
    /// `CACHEDIR.TAG` and isn't matched already. The tag is looked for in the first chunk only; a
    /// later chunk asks the tree whether the first one tagged it.
    fn cache_tagged(
        &self,
        dir: EntryId,
        path: &Path,
        dir_fd: Option<BorrowedFd<'_>>,
        listing: &Listing,
        chunked: bool,
    ) -> bool {
        if dir == self.root {
            return false;
        }
        if chunked {
            return read(self.tree)
                .entry(dir)
                .is_some_and(|entry| entry.rule().is_some());
        }
        let Some(rule) = self
            .options
            .rules
            .as_ref()
            .and_then(|rules| rules.cache_tag())
        else {
            return false;
        };
        let holds_tag = listing
            .iter()
            .any(|(name, meta)| meta.kind == Kind::File && name == CACHE_TAG.as_bytes());
        if !holds_tag {
            return false;
        }
        let valid = match dir_fd {
            Some(fd) => valid_cache_tag_at(fd),
            None => valid_cache_tag(&path.join(CACHE_TAG)),
        };
        if !valid {
            return false;
        }
        write(self.tree).tag(dir, rule);
        true
    }

    /// Sets the rule of every directory in the listing that a rule matches. A sibling is looked
    /// up in the listing, and for a directory read in chunks also among the entries of earlier
    /// chunks. A sibling in a later chunk than the match is missed.
    fn match_rules(
        &self,
        rules: &RuleSet,
        dir: EntryId,
        path: &Path,
        listing: &mut Listing,
        chunked: bool,
    ) {
        for index in 0..listing.len() {
            let (name, meta) = listing.get(index);
            if meta.kind != Kind::Directory || meta.state != State::Ok {
                continue;
            }
            let Ok(name) = std::str::from_utf8(name) else {
                continue;
            };
            let has_sibling = |sibling: &str| {
                listing.contains(sibling.as_bytes())
                    || chunked && {
                        let tree = read(self.tree);
                        tree.children(dir)
                            .any(|child| tree.entry(child).is_some_and(|e| e.name() == sibling))
                    }
            };
            if let Some(rule) = rules.matches(name, path, has_sibling) {
                listing.set_rule(index, rule);
            }
        }
    }

    fn changed(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) && self.job_waiting.load(Ordering::Acquire) {
            self.job_thread.unpark();
        }
    }
}

/// Whether `CACHEDIR.TAG` inside `dir_fd` starts with the cache tag signature. Symlinks aren't
/// followed.
fn valid_cache_tag_at(dir_fd: BorrowedFd<'_>) -> bool {
    use std::io::Read;

    let mut start = [0u8; CACHE_TAG_SIGNATURE.len()];
    attr::open_file_at(dir_fd, CACHE_TAG.as_bytes())
        .map(File::from)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == CACHE_TAG_SIGNATURE)
}

/// Whether the file starts with the cache tag signature. Symlinks aren't followed.
fn valid_cache_tag(path: &Path) -> bool {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    let mut start = [0u8; CACHE_TAG_SIGNATURE.len()];
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == CACHE_TAG_SIGNATURE)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    use super::*;
    use crate::attr::Meta;
    use crate::source::{DirSource, RawEntry};

    struct FailIfCalled(AtomicBool);

    impl DirSource for FailIfCalled {
        fn read_dir(&self, _path: &Path) -> io::Result<Vec<RawEntry>> {
            self.0.store(true, Ordering::SeqCst);
            Ok(Vec::new())
        }
    }

    #[test]
    fn dataless_directory_error_leaves_empty_ok_entry_without_calling_helper() {
        let tree = RwLock::new(Tree::new(OsStr::new("/root"), 1, None));
        let root = read(&tree).root();
        let mut listing = Listing::default();
        listing
            .push(
                b"cloud",
                Meta {
                    kind: Kind::Directory,
                    state: State::Ok,
                    nlink: 1,
                    dev: 1,
                    ino: 2,
                    disk: 0,
                    logical: 0,
                    modified: 0,
                    clone: None,
                    rule: None,
                },
            )
            .unwrap();
        let mut queued = Vec::new();
        assert!(write(&tree).insert_listing(root, &listing, false, &mut queued));
        let cloud = queued[0].0;

        let helper = Arc::new(FailIfCalled(AtomicBool::new(false)));
        let options = ScanOptions {
            blocked_dirs: Some(helper.clone()),
            rules: None,
        };
        let cancelled = || false;
        let walk = Walk {
            tree: &tree,
            options: &options,
            cancelled: &cancelled,
            root,
            system: None,
            queue: Mutex::new(Queue {
                stack: Vec::new(),
                active: 0,
                waiting: 0,
                stop: false,
            }),
            queued: AtomicUsize::new(0),
            waiting: AtomicUsize::new(0),
            ready: Condvar::new(),
            visited: None,
            dirty: AtomicBool::new(false),
            job_waiting: AtomicBool::new(false),
            running: AtomicUsize::new(0),
            job_thread: thread::current(),
        };
        let mut bufs = WorkerBufs::new();
        walk.handle_read_error(
            cloud,
            Path::new("/root/cloud"),
            false,
            io::Error::from_raw_os_error(libc::EDEADLK),
            &mut bufs,
        );

        assert!(!helper.0.load(Ordering::SeqCst));
        let tree = read(&tree);
        assert_eq!(tree.blocked_count(), 0);
        let entry = tree.entry(cloud).unwrap();
        assert_eq!(entry.state(), State::Ok);
        assert_eq!(entry.items(), 0);
        assert_eq!(entry.sizes(), crate::Sizes::default());
    }
}
