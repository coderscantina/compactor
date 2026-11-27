//! Directory traversal, the entry tree and size accounting for Compactor. No UI, no deleting.
//!
//! [`Scan::start`] scans a root into a shared [`Tree`] and reports through [`Event`]s. A job thread
//! per scan runs its jobs one at a time, and each job reads directories with `getattrlistbulk` on
//! a bounded pool of walker threads that end with the job. The tree answers the queries a view
//! needs: children by size, paths, totals, blocked directories and volume figures.
//! [`TreeBuilder`] makes trees for tests without a disk. Sizes follow
//! `docs/contracts/scan-model.md`.

mod attr;
mod builder;
mod index_set;
mod scan;
mod source;
mod tree;
mod volume;
mod walk;

pub mod rules;

pub use builder::TreeBuilder;
pub use rules::{Rule, RuleSet, RulesError};
pub use scan::{Event, JobId, Outcome, Scan, ScanOptions};
pub use source::{DirSource, RawEntry, plain_name, read_dir_at};
pub use tree::{Entry, EntryId, Kind, RuleId, SizeMode, Sizes, State, TOP_FILES, Tree};
pub use volume::Volume;
