//! Rule matching during the scan, on real trees in temp directories and on the rules fixture.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use compactor_scan::{EntryId, Event, JobId, Outcome, RuleSet, Scan, ScanOptions, Sizes, Tree};

fn wait(events: &mpsc::Receiver<Event>, job: JobId) {
    loop {
        if let Event::Done { job: done, outcome } = events.recv().expect("the scan reports")
            && done == job
        {
            assert_eq!(outcome, Outcome::Finished);
            return;
        }
    }
}

fn scan(root: &Path, rules: RuleSet) -> (Scan, mpsc::Receiver<Event>) {
    let (sender, events) = mpsc::channel();
    let options = ScanOptions {
        rules: Some(Arc::new(rules)),
        ..ScanOptions::default()
    };
    let (scan, job) = Scan::start(root, options, move |event| {
        let _ = sender.send(event);
    })
    .unwrap();
    wait(&events, job);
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

/// The tagged entries by path below the root, with their labels.
fn tagged(tree: &Tree, root: &Path) -> BTreeMap<PathBuf, String> {
    tree.reclaimable()
        .map(|id| {
            let path = tree.path(id).unwrap();
            let label = tree.entry(id).unwrap().rule_label().unwrap().to_owned();
            (path.strip_prefix(root).unwrap().to_owned(), label)
        })
        .collect()
}

fn expected(pairs: &[(&str, &str)]) -> BTreeMap<PathBuf, String> {
    pairs
        .iter()
        .map(|(path, label)| (PathBuf::from(path), label.to_string()))
        .collect()
}

/// A project tree with matches, decoys and nested candidates.
fn projects(root: &Path) {
    write(&root.join("rust/Cargo.toml"), 10);
    write(&root.join("rust/target/debug/app"), 5_000);
    write(&root.join("rust/target/debug/node_modules/x.js"), 10);
    write(&root.join("rust/target/debug/package.json"), 10);
    write(&root.join("decoy/target/keep"), 1_000);
    write(&root.join("node/package.json"), 10);
    write(&root.join("node/node_modules/a/package.json"), 10);
    write(
        &root.join("node/node_modules/a/node_modules/b/index.js"),
        3_000,
    );
    write(&root.join("php/vendor/x.php"), 100);
    write(&root.join("web/package.json"), 10);
    write(&root.join("web/.nuxt/app.js"), 700);
}

fn home(root: &Path, user: &str) -> RuleSet {
    RuleSet::new(&root.join("home"), Some(user)).unwrap()
}

const CONTRACT_EXAMPLE: &str = r#"
[[rule]]
label   = "Rust build output"
match   = "target"
sibling = "Cargo.toml"

[[rule]]
label = "Nuxt cache"
match = ".nuxt"
"#;

#[test]
fn matches_need_their_sibling_and_none_nest() {
    let dir = tempfile::tempdir().unwrap();
    projects(dir.path());
    let (scan, _) = scan(dir.path(), home(dir.path(), CONTRACT_EXAMPLE));
    let tree = scan.read();
    assert_eq!(
        tagged(&tree, dir.path()),
        expected(&[
            ("rust/target", "Rust build output"),
            ("node/node_modules", "Node modules"),
            ("web/.nuxt", "Nuxt cache"),
        ])
    );
    let sum = tree.reclaimable().fold(Sizes::default(), |mut sum, id| {
        let sizes = tree.entry(id).unwrap().sizes();
        sum.disk += sizes.disk;
        sum.logical += sizes.logical;
        sum
    });
    assert_eq!(tree.reclaimable_total(), sum);
    assert_eq!(tree.reclaimable_total().logical, 5_020 + 3_010 + 700);
}

#[test]
fn a_valid_cache_tag_marks_its_directory_unless_a_name_rule_matched() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tag = b"Signature: 8a477f597d28d172789f06886806bc55\n# a cache\n";
    for path in [
        "tool/cache/CACHEDIR.TAG",
        "rust/target/CACHEDIR.TAG",
        "CACHEDIR.TAG",
    ] {
        write(&root.join(path), 0);
        fs::write(root.join(path), tag).unwrap();
    }
    write(&root.join("tool/cache/blob"), 100);
    write(&root.join("tool/cache/pkg/package.json"), 10);
    write(&root.join("tool/cache/pkg/node_modules/x.js"), 10);
    write(&root.join("rust/Cargo.toml"), 10);
    write(&root.join("bad/CACHEDIR.TAG"), 43);
    let (scan, _) = scan(root, RuleSet::new(&root.join("home"), None).unwrap());
    assert_eq!(
        tagged(&scan.read(), root),
        expected(&[
            ("rust/target", "Rust build output"),
            ("tool/cache", "Tagged cache"),
        ])
    );
}

#[test]
fn a_home_path_rule_matches_that_one_directory() {
    let dir = tempfile::tempdir().unwrap();
    write(&dir.path().join("home/.cache/tool/blob"), 100);
    write(&dir.path().join("other/.cache/tool/blob"), 100);
    let rules = home(
        dir.path(),
        "[[rule]]\nlabel = \"Tool cache\"\nmatch = \"~/.cache/tool\"\n",
    );
    let (scan, _) = scan(dir.path(), rules);
    assert_eq!(
        tagged(&scan.read(), dir.path()),
        expected(&[("home/.cache/tool", "Tool cache")])
    );
}

#[test]
fn tags_survive_rescans_and_a_rescan_inside_a_match_stays_unmatched() {
    let dir = tempfile::tempdir().unwrap();
    projects(dir.path());
    let (mut scan, events) = scan(dir.path(), RuleSet::builtin());
    let before = tagged(&scan.read(), dir.path());
    let total = scan.read().reclaimable_total();

    for path in [
        "node",
        "node/node_modules",
        "node/node_modules/a",
        "rust/target/debug",
    ] {
        let id = find(&scan.read(), path);
        let job = scan.rescan(id);
        wait(&events, job);
        assert_eq!(tagged(&scan.read(), dir.path()), before, "after {path}");
    }
    assert_eq!(scan.read().reclaimable_total(), total);

    // A full rescan starts over and finds the same matches.
    let root = scan.read().root();
    let job = scan.rescan(root);
    wait(&events, job);
    assert_eq!(tagged(&scan.read(), dir.path()), before);
}

#[test]
fn removing_a_match_takes_it_out_of_the_total() {
    let dir = tempfile::tempdir().unwrap();
    projects(dir.path());
    let (scan, _) = scan(dir.path(), RuleSet::builtin());
    let target = find(&scan.read(), "rust/target");
    let size = scan.read().entry(target).unwrap().sizes();
    let total = scan.read().reclaimable_total();
    assert!(scan.write().remove(target));
    let tree = scan.read();
    assert_eq!(tree.reclaimable().count(), 2);
    assert_eq!(tree.reclaimable_total().disk, total.disk - size.disk);
}

/// Needs `scripts/fixtures.sh correctness` and `COMPACTOR_FIXTURES`.
#[test]
#[ignore]
fn fixture_matches_rules_expected() {
    let root = PathBuf::from(std::env::var("COMPACTOR_FIXTURES").expect("COMPACTOR_FIXTURES"));
    let list = fs::read_to_string(root.join("rules.expected")).unwrap();
    let want: BTreeMap<PathBuf, String> = list
        .lines()
        .map(|line| {
            let (path, label) = line.split_once('\t').expect("path and label");
            (PathBuf::from(path), label.to_owned())
        })
        .collect();
    let rules = root.join("rules");
    let (scan, _) = scan(&rules, RuleSet::builtin());
    assert_eq!(tagged(&scan.read(), &rules), want);
}
