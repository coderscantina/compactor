//! Applying a basket on generated trees in a temp folder: what goes, what the tree says after,
//! and what a failure reports. Items moved to the Trash are deleted from it again by the exact
//! path the Trash gave back.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use compactor_app::basket::apply::{self, Outcome};
use compactor_app::basket::{Basket, model};
use compactor_app::fs_ops;
use compactor_scan::{Event, Scan, ScanOptions, Sizes};

/// A temp folder by its real path, as the app scans it: `/var` is a link, and a permanent
/// delete refuses a path through one.
fn temp() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    (dir, root)
}

fn write(path: &Path, bytes: usize) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, vec![7u8; bytes]).unwrap();
}

/// A name no earlier run left in the Trash.
fn unique(name: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("compactor-test-{}-{nanos}-{name}", std::process::id())
}

fn scan(root: &Path) -> Scan {
    let (sender, events) = mpsc::channel();
    let (scan, _) = Scan::start(root, ScanOptions::default(), move |event| {
        let _ = sender.send(event);
    })
    .unwrap();
    loop {
        if let Event::Done { .. } = events.recv_timeout(Duration::from_secs(30)).unwrap() {
            return scan;
        }
    }
}

fn totals(root: &Path) -> Sizes {
    scan(root).read().totals()
}

/// Marks the folders by name, applies the basket and returns each outcome.
fn apply(scan: &Scan, names: &[&str], permanent: bool) -> Vec<(PathBuf, Outcome)> {
    let root = {
        let tree = scan.read();
        tree.path(tree.root()).unwrap()
    };
    let mut basket = Basket::default();
    basket.set_permanent(permanent);
    {
        let tree = scan.read();
        for name in names {
            let id = model::resolve(&tree, &root.join(name)).unwrap();
            basket.toggle(&tree, id);
        }
    }
    let (jobs, skipped) = apply::plan(&basket, fs_ops::access, false);
    assert!(skipped.is_empty());
    let mut outcomes = vec![None; jobs.len()];
    apply::run(
        &root,
        &jobs,
        None,
        &AtomicBool::new(false),
        |index, outcome| outcomes[index] = Some(outcome),
    );
    let rescan = apply::update_tree(&mut scan.write(), &jobs, &outcomes);
    assert!(rescan.is_empty());
    jobs.into_iter()
        .zip(outcomes)
        .map(|(job, outcome)| (job.path, outcome.unwrap()))
        .collect()
}

#[test]
fn three_folders_go_to_the_trash_and_the_tree_matches_a_fresh_scan() {
    let (_dir, root) = temp();
    let names: Vec<String> = ["a", "b", "c"].iter().map(|name| unique(name)).collect();
    for (index, name) in names.iter().enumerate() {
        write(&root.join(name).join("inner/file"), 10_000 * (index + 1));
        write(&root.join(name).join("other"), 3_000);
    }
    write(&root.join("kept/file"), 50_000);
    let scan = scan(&root);

    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let outcomes = apply(&scan, &names, false);
    let mut trashed = Vec::new();
    for (path, outcome) in &outcomes {
        let Outcome::Trashed(location) = outcome else {
            panic!("{} was not trashed: {outcome:?}", path.display());
        };
        assert!(!path.exists());
        assert!(location.exists());
        trashed.push(location.clone());
    }
    assert!(root.join("kept/file").exists());
    assert_eq!(scan.read().totals(), totals(&root));

    for location in trashed {
        if let Err(error) = std::fs::remove_dir_all(&location) {
            eprintln!("left in the Trash: {} ({error})", location.display());
        }
    }
}

#[test]
fn a_permanent_delete_removes_the_files() {
    let (_dir, root) = temp();
    write(&root.join("gone/deep/file"), 40_000);
    write(&root.join("also/file"), 2_000);
    write(&root.join("kept/file"), 10_000);
    let scan = scan(&root);

    let outcomes = apply(&scan, &["gone", "also"], true);
    assert!(
        outcomes
            .iter()
            .all(|(_, outcome)| *outcome == Outcome::Deleted)
    );
    assert!(!root.join("gone").exists());
    assert!(!root.join("also").exists());
    assert_eq!(scan.read().totals(), totals(&root));
}

#[test]
fn a_failing_item_reports_itself_and_the_rest_still_applies() {
    let (_dir, root) = temp();
    write(&root.join("locked/file"), 20_000);
    write(&root.join("fine/file"), 30_000);
    let locked = root.join("locked");
    std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o555)).unwrap();
    let scan = scan(&root);

    let outcomes = apply(&scan, &["locked", "fine"], true);
    std::fs::set_permissions(&locked, PermissionsExt::from_mode(0o755)).unwrap();
    for (path, outcome) in &outcomes {
        if path.ends_with("locked") {
            assert_eq!(
                *outcome,
                Outcome::Failed {
                    reason: "Permission denied".into(),
                    partial: false
                }
            );
        } else {
            assert_eq!(*outcome, Outcome::Deleted);
        }
    }
    assert!(locked.join("file").exists());
    assert!(!root.join("fine").exists());
    assert_eq!(scan.read().totals(), totals(&root));
}
