//! Applying a basket: removing each item on a background thread, then updating the tree.
//!
//! [`plan`] turns the basket into jobs, [`run`] removes them one by one and reports each result,
//! [`update_tree`] takes the removed entries out of the tree. Apply is the only code path that
//! removes anything, and [`run`] checks every path against the scan root right before.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use compactor_scan::{EntryId, Sizes, Tree};

use super::model::{Basket, Destination};
use crate::fs_ops::{self, Access};

/// Removes an item the user can't remove themselves. Milestone 08 sets one that asks the root
/// helper, with [`super::set_helper`].
pub type HelperDelete = Arc<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum How {
    Trash,
    Delete,
    /// Deleted for good by the root helper.
    Helper,
}

/// One item to remove.
#[derive(Clone, Debug)]
pub struct Job {
    pub path: PathBuf,
    pub id: EntryId,
    pub sizes: Sizes,
    pub how: How,
}

/// An item the plan leaves out, and why.
#[derive(Clone, Debug)]
pub struct Skip {
    pub path: PathBuf,
    pub sizes: Sizes,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Moved to the Trash, now at this path.
    Trashed(PathBuf),
    Deleted,
    Failed {
        reason: String,
        /// Part of a folder went, so the folder needs a rescan.
        partial: bool,
    },
    /// Not started because the user stopped the apply.
    Cancelled,
}

impl Outcome {
    pub fn removed(&self) -> bool {
        matches!(self, Outcome::Trashed(_) | Outcome::Deleted)
    }
}

/// The jobs for a basket. Items the user can't remove go to the helper when there is one and
/// are skipped otherwise; items whose entry is missing are skipped.
pub fn plan(
    basket: &Basket,
    access: impl Fn(&Path) -> Access,
    helper: bool,
) -> (Vec<Job>, Vec<Skip>) {
    let mut jobs = Vec::new();
    let mut skipped = Vec::new();
    for item in basket.items() {
        let skip = |reason: &str| Skip {
            path: item.path.clone(),
            sizes: item.sizes,
            reason: reason.into(),
        };
        let Some(id) = item.id else {
            skipped.push(skip("Not in the scan right now"));
            continue;
        };
        let how = match (access(&item.path), basket.destination(item)) {
            (Access::Gone, _) => {
                skipped.push(skip("Already gone"));
                continue;
            }
            (Access::NeedsHelper(_), _) if helper => How::Helper,
            (Access::NeedsHelper(reason), _) => {
                skipped.push(skip(&format!("Needs the helper: {reason}")));
                continue;
            }
            (Access::Removable, Destination::Trash) => How::Trash,
            (Access::Removable, Destination::Permanent) => How::Delete,
        };
        jobs.push(Job {
            path: item.path.clone(),
            id,
            sizes: item.sizes,
            how,
        });
    }
    (jobs, skipped)
}

/// Whether removing `path` is allowed in a scan of `root`: strictly inside it, nothing else.
pub fn inside(root: &Path, path: &Path) -> bool {
    path.is_absolute() && path != root && path.starts_with(root)
}

/// Removes each job in order and reports its outcome. Blocks; run it off the main thread.
/// After `cancel` is set, the running permanent delete stops between entries and the remaining
/// jobs report [`Outcome::Cancelled`].
pub fn run(
    root: &Path,
    jobs: &[Job],
    helper: Option<&HelperDelete>,
    cancel: &AtomicBool,
    mut report: impl FnMut(usize, Outcome),
) {
    for (index, job) in jobs.iter().enumerate() {
        let outcome = if cancel.load(Ordering::Relaxed) {
            Outcome::Cancelled
        } else if !inside(root, &job.path) {
            Outcome::Failed {
                reason: "Outside the scanned folder".into(),
                partial: false,
            }
        } else {
            remove(job, helper, cancel)
        };
        report(index, outcome);
    }
}

fn remove(job: &Job, helper: Option<&HelperDelete>, cancel: &AtomicBool) -> Outcome {
    let failed = |error: io::Error, partial| Outcome::Failed {
        reason: reason(&error),
        partial,
    };
    match job.how {
        How::Trash => match fs_ops::trash(&job.path) {
            Ok(location) => Outcome::Trashed(location),
            Err(error) => failed(error, false),
        },
        How::Delete => match fs_ops::delete(&job.path, cancel) {
            Ok(()) => Outcome::Deleted,
            Err(incomplete) => failed(incomplete.error, incomplete.partial),
        },
        How::Helper => match helper.map(|delete| delete(&job.path)) {
            Some(Ok(())) => Outcome::Deleted,
            Some(Err(error)) => failed(error, true),
            None => failed(io::Error::other("No helper"), false),
        },
    }
}

/// A failure as a short sentence.
fn reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "Permission denied".into(),
        io::ErrorKind::Interrupted => "Stopped".into(),
        io::ErrorKind::NotFound => "Already gone".into(),
        _ => {
            let text = error.to_string();
            // `Operation not permitted (os error 1)` reads better without the code.
            text.split(" (os error").next().unwrap_or(&text).to_string()
        }
    }
}

/// Takes the removed entries out of the tree, updating every ancestor. Returns the folders to
/// rescan because part of their contents went.
pub fn update_tree(tree: &mut Tree, jobs: &[Job], outcomes: &[Option<Outcome>]) -> Vec<EntryId> {
    let mut rescan = Vec::new();
    for (job, outcome) in jobs.iter().zip(outcomes) {
        match outcome {
            Some(outcome) if outcome.removed() => {
                tree.remove(job.id);
            }
            Some(Outcome::Failed { partial: true, .. }) if tree.entry(job.id).is_some() => {
                rescan.push(job.id);
            }
            _ => {}
        }
    }
    rescan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_strictly_inside_the_root_may_go() {
        let root = Path::new("/tmp/scan");
        assert!(inside(root, Path::new("/tmp/scan/a")));
        assert!(!inside(root, Path::new("/tmp/scan")));
        assert!(!inside(root, Path::new("/tmp/scanner/a")));
        assert!(!inside(root, Path::new("/tmp/other")));
        assert!(!inside(root, Path::new("scan/a")));
    }

    #[test]
    fn a_path_outside_the_root_is_refused_before_anything_happens() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        std::fs::write(&outside, b"x").unwrap();
        let job = Job {
            path: outside.clone(),
            id: compactor_scan::TreeBuilder::new("/r").build().root(),
            sizes: Sizes::default(),
            how: How::Delete,
        };
        let mut outcomes = Vec::new();
        run(
            &dir.path().join("root"),
            &[job],
            None,
            &AtomicBool::new(false),
            |_, outcome| outcomes.push(outcome),
        );
        assert!(matches!(outcomes[0], Outcome::Failed { .. }));
        assert!(outside.exists());
    }
}
