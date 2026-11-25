//! Applying a basket: removing each item on a background thread, then updating the tree.
//!
//! [`plan`] turns the basket into jobs, [`run`] removes them one by one and reports each result,
//! [`update_tree`] takes the removed entries out of the tree. Apply is the only code path that
//! removes anything, and [`run`] checks every path against the scan root right before.
//!
//! When jobs go to the root helper, [`run`] opens it once before the first job: macOS asks for
//! an administrator's password right after the user confirmed, before anything is removed. If
//! the user cancels, the helper's jobs stay and the others go as they would without them.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use compactor_scan::{EntryId, Sizes, Tree};

use super::model::{Basket, Destination};
use crate::fs_ops::{self, Access};

/// Opens the root helper for one Apply, with the system password prompt, and returns the
/// delete for the items the user can't remove themselves. On failure, the outcome every helper
/// job of the Apply gets. Set with [`super::set_helper`].
pub type Helper = Arc<dyn Fn() -> Result<HelperDelete, Outcome> + Send + Sync>;

/// Removes one item through the root helper, for one Apply. Dropping it ends the Apply's
/// authorization.
pub type HelperDelete = Box<dyn Fn(&Path) -> io::Result<()> + Send>;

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
    /// A helper item not started because the administrator's password wasn't given.
    Unauthorized,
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
/// jobs report [`Outcome::Cancelled`]. The helper is opened once, and only when a job needs it.
pub fn run(
    root: &Path,
    jobs: &[Job],
    helper: Option<&Helper>,
    cancel: &AtomicBool,
    mut report: impl FnMut(usize, Outcome),
) {
    let helper = jobs
        .iter()
        .any(|job| job.how == How::Helper)
        .then(|| match helper {
            Some(open) => open(),
            None => Err(Outcome::Failed {
                reason: "No helper".into(),
                partial: false,
            }),
        });
    for (index, job) in jobs.iter().enumerate() {
        let outcome = if cancel.load(Ordering::Relaxed) {
            Outcome::Cancelled
        } else if !inside(root, &job.path) {
            Outcome::Failed {
                reason: "Outside the scanned folder".into(),
                partial: false,
            }
        } else {
            remove(job, helper.as_ref(), cancel)
        };
        report(index, outcome);
    }
}

fn remove(
    job: &Job,
    helper: Option<&Result<HelperDelete, Outcome>>,
    cancel: &AtomicBool,
) -> Outcome {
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
        How::Helper => match helper {
            Some(Ok(delete)) => match delete(&job.path) {
                Ok(()) => Outcome::Deleted,
                Err(error) => failed(error, true),
            },
            Some(Err(outcome)) => outcome.clone(),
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

    /// A helper that counts how often it was opened and answers with `open`.
    fn helper(
        opened: &Arc<std::sync::atomic::AtomicUsize>,
        open: fn() -> Result<HelperDelete, Outcome>,
    ) -> Helper {
        let opened = Arc::clone(opened);
        Arc::new(move || {
            opened.fetch_add(1, Ordering::Relaxed);
            open()
        })
    }

    fn jobs(root: &Path, hows: &[How]) -> Vec<Job> {
        let id = compactor_scan::TreeBuilder::new("/r").build().root();
        hows.iter()
            .enumerate()
            .map(|(index, how)| Job {
                path: root.join(index.to_string()),
                id,
                sizes: Sizes::default(),
                how: *how,
            })
            .collect()
    }

    fn outcomes(root: &Path, jobs: &[Job], helper: &Helper) -> Vec<Outcome> {
        let mut outcomes = Vec::new();
        run(
            root,
            jobs,
            Some(helper),
            &AtomicBool::new(false),
            |_, outcome| outcomes.push(outcome),
        );
        outcomes
    }

    #[test]
    fn the_helper_is_opened_once_per_apply_and_only_for_its_items() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let opened = Arc::default();
        let granted = helper(&opened, || Ok(Box::new(|_| Ok(()))));

        let mine = jobs(&root, &[How::Delete]);
        std::fs::write(&mine[0].path, b"x").unwrap();
        assert_eq!(outcomes(&root, &mine, &granted), [Outcome::Deleted]);
        assert_eq!(opened.load(Ordering::Relaxed), 0);

        let theirs = jobs(&root, &[How::Helper, How::Helper, How::Helper]);
        assert_eq!(
            outcomes(&root, &theirs, &granted),
            vec![Outcome::Deleted; 3]
        );
        assert_eq!(opened.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_cancelled_prompt_keeps_the_helper_items_and_removes_the_rest() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let opened = Arc::default();
        let cancelled = helper(&opened, || Err(Outcome::Unauthorized));
        let jobs = jobs(&root, &[How::Helper, How::Delete, How::Helper]);
        std::fs::write(&jobs[1].path, b"x").unwrap();
        assert_eq!(
            outcomes(&root, &jobs, &cancelled),
            [
                Outcome::Unauthorized,
                Outcome::Deleted,
                Outcome::Unauthorized
            ]
        );
        assert!(!jobs[1].path.exists());
        assert_eq!(opened.load(Ordering::Relaxed), 1);
    }
}
