//! Running scans on a background thread against a shared tree.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::rules::RuleSet;
use crate::source::DirSource;
use crate::tree::{EntryId, Tree};
use crate::walk;

/// Progress notifications are sent at most this often.
pub(crate) const PROGRESS_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Clone, Default)]
pub struct ScanOptions {
    /// Lists directories the scanner can't read itself. Without it they are marked blocked.
    pub blocked_dirs: Option<Arc<dyn DirSource>>,
    /// Tags the directories these rules match, see `docs/contracts/rules.md`. Without it nothing
    /// is tagged. [`Scan::set_rules`] changes it for later jobs.
    pub rules: Option<Arc<RuleSet>>,
}

/// One scan or rescan. Jobs run one at a time in the order they were started.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct JobId(u64);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Finished,
    Cancelled,
}

/// Lightweight notifications. The data is in the tree, read it with [`Scan::read`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The tree changed. Sent at most every 16 ms while a job runs.
    Progress { job: JobId },
    /// Sent exactly once per job, after its last change to the tree.
    Done { job: JobId, outcome: Outcome },
}

struct Job {
    id: JobId,
    target: EntryId,
    epoch: u64,
    rules: Option<Arc<RuleSet>>,
}

/// A scan of one root: the tree and the background threads that fill it.
///
/// Locking rule: the scanner takes the write lock once per directory to insert its entries (once
/// per 4,096 entries for larger directories) and never holds it during I/O. Readers take [`Scan::read`] for one frame's work and drop it before
/// the frame ends, never across an await. The tree is consistent whenever a reader gets the lock.
/// Removing entries after a delete may happen while a job runs. Entries the job would have
/// added below a removed directory are dropped.
///
/// Dropping the scan cancels its jobs and joins its threads.
pub struct Scan {
    tree: Arc<RwLock<Tree>>,
    jobs: Option<mpsc::Sender<Job>>,
    epoch: Arc<AtomicU64>,
    next_job: u64,
    worker: Option<JoinHandle<()>>,
    rules: Option<Arc<RuleSet>>,
}

impl Scan {
    /// Starts a full scan of `root`, a directory, on background threads. `on_event` is called on
    /// the scan's job thread, never on two threads. Returns the scan and the id of the initial job.
    pub fn start(
        root: impl Into<PathBuf>,
        options: ScanOptions,
        mut on_event: impl FnMut(Event) + Send + 'static,
    ) -> io::Result<(Scan, JobId)> {
        let root = std::path::absolute(root.into())?;
        let metadata = std::fs::metadata(&root)?;
        if !metadata.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let dev = std::os::unix::fs::MetadataExt::dev(&metadata);
        let rules = options.rules.clone();
        // The root job reads the volume figures beside the walk.
        let tree = Arc::new(RwLock::new(Tree::new(root.as_os_str(), dev, None)));
        let epoch = Arc::new(AtomicU64::new(0));
        let (jobs, queue) = mpsc::channel::<Job>();
        let worker = {
            let tree = Arc::clone(&tree);
            let epoch = Arc::clone(&epoch);
            std::thread::Builder::new()
                .name("compactor-scan".into())
                .spawn(move || {
                    for job in queue {
                        let cancelled = || epoch.load(Ordering::Relaxed) != job.epoch;
                        let outcome = if cancelled() {
                            Outcome::Cancelled
                        } else {
                            let mut progress = || on_event(Event::Progress { job: job.id });
                            let options = ScanOptions {
                                rules: job.rules,
                                ..options.clone()
                            };
                            walk::rescan(&tree, job.target, &options, &cancelled, &mut progress)
                        };
                        // In place and in microseconds: realloc gives back the tail.
                        write(&tree).shrink_to_fit();
                        on_event(Event::Done {
                            job: job.id,
                            outcome,
                        });
                    }
                })?
        };
        let mut scan = Scan {
            tree,
            jobs: Some(jobs),
            epoch,
            next_job: 0,
            worker: Some(worker),
            rules,
        };
        let root = scan.read().root();
        let job = scan.rescan(root);
        Ok((scan, job))
    }

    /// Queues a rescan. A directory's subtree is replaced, a file is re-read, the root gets a
    /// full scan. An entry whose path no longer exists is removed.
    pub fn rescan(&mut self, target: EntryId) -> JobId {
        let id = JobId(self.next_job);
        self.next_job += 1;
        let job = Job {
            id,
            target,
            epoch: self.epoch.load(Ordering::Relaxed),
            rules: self.rules.clone(),
        };
        if let Some(jobs) = &self.jobs {
            // The worker only stops after the sender is dropped.
            jobs.send(job).expect("the scan thread runs");
        }
        id
    }

    /// The rules for the jobs started from now on, such as the rules file read again before a
    /// rescan. Tags outside a rescanned subtree keep the ids of the rules they were matched with.
    pub fn set_rules(&mut self, rules: Option<Arc<RuleSet>>) {
        self.rules = rules;
    }

    /// Cancels the running job and every queued one. Each still gets its [`Event::Done`].
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::Relaxed);
    }

    pub fn read(&self) -> RwLockReadGuard<'_, Tree> {
        read(&self.tree)
    }

    /// For changes outside a scan, such as [`Tree::remove`] after a delete.
    pub fn write(&self) -> RwLockWriteGuard<'_, Tree> {
        write(&self.tree)
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel();
        self.jobs = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// A panic on the scan thread leaves the tree consistent per batch, so poisoning is ignored.
pub(crate) fn read(tree: &RwLock<Tree>) -> RwLockReadGuard<'_, Tree> {
    tree.read().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn write(tree: &RwLock<Tree>) -> RwLockWriteGuard<'_, Tree> {
    tree.write().unwrap_or_else(PoisonError::into_inner)
}
