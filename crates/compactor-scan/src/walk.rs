//! The single-threaded walker. Milestone 02 replaces it with a parallel one on
//! `getattrlistbulk` behind the same [`crate::Scan`] interface.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::RwLock;

use crate::scan::{Outcome, ScanOptions, read, write};
use crate::source::{self, RawEntry};
use crate::tree::{EntryId, State, Tree};
use crate::volume::Volume;

/// Re-reads `target` and everything below it into the tree. A directory is emptied first and
/// fills again batch by batch, one directory per batch. Rescanning the root also re-reads the
/// volume figures.
pub(crate) fn rescan(
    tree: &RwLock<Tree>,
    target: EntryId,
    options: &ScanOptions,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(),
) -> Outcome {
    let Some(path) = read(tree).path(target) else {
        return Outcome::Finished;
    };
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) => {
            if error.kind() == io::ErrorKind::NotFound {
                write(tree).remove(target);
                progress();
            }
            return Outcome::Finished;
        }
    };
    let name = path
        .file_name()
        .map_or_else(OsString::new, ToOwned::to_owned);
    let raw = RawEntry::from_metadata(name, &metadata);
    let walk_on = {
        let mut tree = write(tree);
        if tree.entry(target).is_none() {
            return Outcome::Finished;
        }
        if target == tree.root() {
            tree.set_volume(Volume::of(&path).ok());
        }
        tree.reset(target, &raw)
    };
    progress();
    if !walk_on {
        return Outcome::Finished;
    }
    walk(tree, vec![(target, path)], options, cancelled, progress)
}

fn walk(
    tree: &RwLock<Tree>,
    mut stack: Vec<(EntryId, PathBuf)>,
    options: &ScanOptions,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(),
) -> Outcome {
    while let Some((dir, path)) = stack.pop() {
        if cancelled() {
            return Outcome::Cancelled;
        }
        // I/O happens before the lock is taken.
        let listing = source::read_dir(&path).or_else(|error| match &options.blocked_dirs {
            Some(other) if error.kind() != io::ErrorKind::NotFound => other.read_dir(&path),
            _ => Err(error),
        });
        let mut tree = write(tree);
        match listing {
            Ok(entries) => {
                for raw in &entries {
                    let Some(id) = tree.insert(dir, raw) else {
                        break;
                    };
                    let entry = tree.entry(id).expect("just inserted");
                    if entry.kind() == crate::Kind::Directory && entry.state() == State::Ok {
                        stack.push((id, path.join(&raw.name)));
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                tree.remove(dir);
            }
            Err(_) => tree.mark_blocked(dir),
        }
        drop(tree);
        progress();
    }
    Outcome::Finished
}
