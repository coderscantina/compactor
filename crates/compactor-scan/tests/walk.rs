//! The walker on real trees in temp directories, and on the generated fixtures.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use compactor_scan::{
    EntryId, Event, JobId, Kind, Outcome, Scan, ScanOptions, SizeMode, Sizes, State, Tree,
};

/// Waits for the `Done` of `job` and returns its outcome.
fn wait(events: &mpsc::Receiver<Event>, job: JobId) -> Outcome {
    loop {
        if let Event::Done { job: done, outcome } = events.recv().expect("the scan reports")
            && done == job
        {
            return outcome;
        }
    }
}

fn scan(root: &Path) -> (Scan, mpsc::Receiver<Event>) {
    let (sender, events) = mpsc::channel();
    let (scan, job) = Scan::start(root, ScanOptions::default(), move |event| {
        let _ = sender.send(event);
    })
    .unwrap();
    assert_eq!(wait(&events, job), Outcome::Finished);
    (scan, events)
}

fn write(path: &Path, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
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

/// Every entry by path, with what a view shows of it. Hard links are left out of the state,
/// since which path counts depends on traversal order.
fn dump(tree: &Tree) -> BTreeMap<PathBuf, (Kind, Option<State>, u64)> {
    let mut out = BTreeMap::new();
    let mut stack = vec![tree.root()];
    while let Some(id) = stack.pop() {
        let entry = tree.entry(id).unwrap();
        let state = (entry.state() != State::Linked).then_some(entry.state());
        out.insert(tree.path(id).unwrap(), (entry.kind(), state, entry.items()));
        stack.extend(tree.children(id));
    }
    out
}

/// Every directory equals the sums of its children plus its own allocation, which is zero on
/// APFS.
fn assert_consistent(tree: &Tree) {
    fn check(tree: &Tree, id: EntryId) -> (Sizes, u64) {
        let (mut sum, mut items) = (Sizes::default(), 0);
        for child in tree.children(id) {
            let (sizes, below) = check(tree, child);
            sum.disk += sizes.disk;
            sum.logical += sizes.logical;
            items += below + 1;
        }
        let entry = tree.entry(id).unwrap();
        if entry.kind() == Kind::Directory {
            assert_eq!(entry.sizes(), sum, "{:?}", tree.path(id));
            assert_eq!(entry.items(), items, "{:?}", tree.path(id));
        }
        (entry.sizes(), entry.items())
    }
    check(tree, tree.root());
}

#[test]
fn hard_links_count_once_and_columns_add_up() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("a/one"), 10_000);
    fs::create_dir(dir.path().join("b")).unwrap();
    fs::hard_link(dir.path().join("a/one"), dir.path().join("b/two")).unwrap();
    std::os::unix::fs::symlink("a/one", dir.path().join("link")).unwrap();

    let (scan, _) = scan(dir.path());
    let tree = scan.read();
    let (one, two) = (find(&tree, "a/one"), find(&tree, "b/two"));
    let states = [one, two].map(|id| tree.entry(id).unwrap().state());
    assert!(states.contains(&State::Ok) && states.contains(&State::Linked));
    assert_eq!(tree.totals().logical, 10_000 + "a/one".len() as u64);
    assert_eq!(tree.entry(tree.root()).unwrap().items(), 5);
    assert_eq!(
        tree.entry(find(&tree, "link")).unwrap().kind(),
        Kind::Symlink
    );
    assert_consistent(&tree);
}

#[test]
fn remove_after_delete_matches_a_fresh_scan() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("keep/a"), 5_000);
    write(&dir.path().join("gone/b/c"), 7_000);
    let (scan, _) = scan(dir.path());

    let gone = find(&scan.read(), "gone");
    fs::remove_dir_all(dir.path().join("gone")).unwrap();
    assert!(scan.write().remove(gone));

    let (fresh, _) = self::scan(dir.path());
    assert_eq!(scan.read().totals(), fresh.read().totals());
    assert_eq!(dump(&scan.read()), dump(&fresh.read()));
    assert_consistent(&scan.read());
}

#[test]
fn subtree_rescan_matches_a_full_scan() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("sub/old"), 4_000);
    write(&dir.path().join("sub/deeper/stay"), 9_000);
    write(&dir.path().join("outside"), 1_000);
    fs::hard_link(
        dir.path().join("outside"),
        dir.path().join("sub/inner-link"),
    )
    .unwrap();
    let (mut scan, events) = scan(dir.path());

    fs::remove_file(dir.path().join("sub/old")).unwrap();
    write(&dir.path().join("sub/new/file"), 20_000);
    let sub = find(&scan.read(), "sub");
    let job = scan.rescan(sub);
    assert_eq!(wait(&events, job), Outcome::Finished);

    let (fresh, _) = self::scan(dir.path());
    assert_eq!(scan.read().totals(), fresh.read().totals());
    assert_eq!(dump(&scan.read()), dump(&fresh.read()));
    assert_eq!(scan.read().entry(sub).unwrap().items(), 5);
    assert_consistent(&scan.read());
}

#[test]
fn file_rescan_updates_in_place_and_removes_missing() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("d/f"), 100);
    let (mut scan, events) = scan(dir.path());
    let file = find(&scan.read(), "d/f");

    write(&dir.path().join("d/f"), 50_000);
    let job = scan.rescan(file);
    wait(&events, job);
    assert_eq!(
        scan.read().entry(file).unwrap().size(SizeMode::Logical),
        50_000
    );
    assert_eq!(scan.read().totals().logical, 50_000);

    fs::remove_file(dir.path().join("d/f")).unwrap();
    let job = scan.rescan(file);
    wait(&events, job);
    assert!(scan.read().entry(file).is_none());
    assert_eq!(scan.read().totals(), Sizes::default());
}

#[test]
fn unreadable_directory_is_blocked() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("locked/secret"), 3_000);
    write(&dir.path().join("open"), 1_000);
    let locked = dir.path().join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let (scan, _) = scan(dir.path());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    let tree = scan.read();
    assert_eq!(tree.blocked_count(), 1);
    let entry = tree.entry(find(&tree, "locked")).unwrap();
    assert_eq!((entry.state(), entry.items()), (State::Blocked, 0));
    assert_eq!(tree.totals().logical, 1_000);
}

#[test]
fn cancel_ends_every_job_once() {
    let dir = tempfile::tempdir().unwrap();
    for n in 0..50 {
        write(&dir.path().join(format!("d{n}/f")), 10);
    }
    let (sender, events) = mpsc::channel();
    let (resume, paused) = mpsc::channel::<()>();
    let mut first = true;
    let (mut scan, initial) = Scan::start(dir.path(), ScanOptions::default(), move |event| {
        // Hold the walker inside its first batch until the test has cancelled.
        if first && matches!(event, Event::Progress { .. }) {
            first = false;
            paused.recv().unwrap();
        }
        let _ = sender.send(event);
    })
    .unwrap();
    let root = scan.read().root();
    let queued = scan.rescan(root);
    scan.cancel();
    resume.send(()).unwrap();

    let mut done = Vec::new();
    while done.len() < 2 {
        if let Event::Done { job, outcome } = events.recv().unwrap() {
            done.push((job, outcome));
        }
    }
    assert_eq!(
        done,
        [(initial, Outcome::Cancelled), (queued, Outcome::Cancelled)]
    );
    assert_consistent(&scan.read());

    let job = scan.rescan(root);
    assert_eq!(wait(&events, job), Outcome::Finished);
    assert_eq!(scan.read().entry(root).unwrap().items(), 100);
    drop(scan);
    assert!(events.try_recv().is_err(), "no event after the last Done");
}

/// Needs `scripts/fixtures.sh correctness` and `COMPACTOR_FIXTURES`.
#[test]
#[ignore]
fn fixture_totals_match_the_manifest() {
    let root = PathBuf::from(std::env::var("COMPACTOR_FIXTURES").expect("COMPACTOR_FIXTURES"));
    let manifest = fs::read_to_string(root.join("manifest.tsv")).unwrap();
    let mut checked = 0;
    for line in manifest.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, disk, logical, items, blocked] = fields[..] else {
            panic!("bad manifest line {line:?}");
        };
        let (scan, _) = scan(&root.join(name));
        let tree = scan.read();
        let actual = (
            tree.totals().disk,
            tree.totals().logical,
            tree.entry(tree.root()).unwrap().items(),
            tree.blocked_count(),
        );
        let expected = (
            disk.parse().unwrap(),
            logical.parse().unwrap(),
            items.parse().unwrap(),
            blocked.parse().unwrap(),
        );
        assert_eq!(actual, expected, "{name}");
        assert_consistent(&tree);
        checked += 1;
    }
    assert!(checked >= 7, "every correctness group is in the manifest");
}
