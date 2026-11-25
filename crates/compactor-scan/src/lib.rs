//! Directory traversal, the entry tree and size accounting for Compactor. No UI, no deleting.
//!
//! [`Scan::start`] scans a root on a background thread into a shared [`Tree`] and reports through
//! [`Event`]s. The tree answers the queries a view needs: children by size, paths, totals,
//! blocked directories and volume figures. [`TreeBuilder`] makes trees for tests without a disk.
//! Sizes follow `docs/contracts/scan-model.md`.

mod builder;
mod scan;
mod source;
mod tree;
mod volume;
mod walk;

pub mod rules;

pub use builder::TreeBuilder;
pub use rules::{Rule, RuleSet, RulesError};
pub use scan::{Event, JobId, Outcome, Scan, ScanOptions};
pub use source::{DirSource, RawEntry};
pub use tree::{Entry, EntryId, Kind, RuleId, SizeMode, Sizes, State, Tree};
pub use volume::Volume;
