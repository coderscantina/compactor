//! Running scans on a background thread against a shared tree.

use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::source::DirSource;
use crate::tree::{EntryId, Tree};
use crate::volume::Volume;
use crate::walk;

/// Progress notifications are sent at most this often.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(16);

#[derive(Clone, Default)]
pub struct ScanOptions {
    /// Lists directories the scanner can't read itself. Without it they are marked blocked.
    pub blocked_dirs: Option<Arc<dyn DirSource>>,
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
}

/// A scan of one root: the tree and the background thread that fills it.
///
/// Locking rule: the scanner takes the write lock once per directory to insert its entries and
/// never holds it during I/O. Readers take [`Scan::read`] for one frame's work and drop it before
/// the frame ends, never across an await. The tree is consistent whenever a reader gets the lock.
/// Removing entries after a delete may happen while a job runs. Entries the job would have
/// added below a removed directory are dropped.
///
/// Dropping the scan cancels its jobs and joins the thread.
pub struct Scan {
    tree: Arc<RwLock<Tree>>,
    jobs: Option<mpsc::Sender<Job>>,
    epoch: Arc<AtomicU64>,
    next_job: u64,
    worker: Option<JoinHandle<()>>,
}

impl Scan {
    /// Starts a full scan of `root`, a directory, on a background thread. `on_event` is called on
    /// that thread. Returns the scan and the id of the initial job.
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
        let tree = Arc::new(RwLock::new(Tree::new(
            root.as_os_str(),
            dev,
            Volume::of(&root).ok(),
        )));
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
                            let mut last = None::<Instant>;
                            let mut progress = || {
                                if last.is_none_or(|last| last.elapsed() >= PROGRESS_INTERVAL) {
                                    last = Some(Instant::now());
                                    on_event(Event::Progress { job: job.id });
                                }
                            };
                            walk::rescan(&tree, job.target, &options, &cancelled, &mut progress)
                        };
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
        };
        if let Some(jobs) = &self.jobs {
            // The worker only stops after the sender is dropped.
            jobs.send(job).expect("the scan thread runs");
        }
        id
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
