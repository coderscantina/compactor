use std::path::Path;
use std::time::Instant;

use compactor_scan::{RuleSet, RulesError};

const HOME: &str = "/Users/test";

const CONTRACT_EXAMPLE: &str = r#"
[[rule]]
label   = "Rust build output"
match   = "target"
sibling = "Cargo.toml"

[[rule]]
label = "Nuxt cache"
match = ".nuxt"
"#;

fn set(user: &str) -> RuleSet {
    RuleSet::new(Path::new(HOME), Some(user)).unwrap()
}

fn err(user: &str) -> RulesError {
    RuleSet::new(Path::new(HOME), Some(user)).unwrap_err()
}

/// Matches `name` inside `/work/p` with the given siblings.
fn label<'a>(set: &'a RuleSet, name: &str, siblings: &[&str]) -> Option<&'a str> {
    let path = Path::new("/work/p").join(name);
    set.matches(name, &path, |s| siblings.contains(&s))
        .map(|id| set.label(id))
}

#[test]
fn builtin_list_parses_and_every_rule_is_built_in() {
    let set = RuleSet::builtin();
    assert_eq!(set.rules().len(), 16);
    assert!(set.rules().iter().all(|r| r.built_in));
    let ids: Vec<_> = set.rules().iter().map(|r| r.id.0.get() as usize).collect();
    assert_eq!(ids, (1..=16).collect::<Vec<_>>());
}

#[test]
fn builtin_names_need_their_sibling() {
    let set = RuleSet::builtin();
    assert_eq!(
        label(&set, "node_modules", &["package.json"]),
        Some("Node modules")
    );
    assert_eq!(label(&set, "node_modules", &[]), None);
    assert_eq!(
        label(&set, "target", &["Cargo.toml"]),
        Some("Rust build output")
    );
    assert_eq!(label(&set, "target", &["Makefile"]), None);
    assert_eq!(
        label(&set, "vendor", &["composer.json"]),
        Some("Composer vendor")
    );
    assert_eq!(label(&set, "vendor", &[]), None);
    assert_eq!(
        label(&set, ".next", &["package.json"]),
        Some("Next build output")
    );
    assert_eq!(
        label(&set, "__pycache__", &[]),
        Some("Python bytecode cache")
    );
    assert_eq!(
        label(&set, ".venv", &[]),
        Some("Python virtual environment")
    );
    assert_eq!(label(&set, "src", &["package.json"]), None);
}

#[test]
fn builtin_paths_match_only_under_home() {
    let set = RuleSet::new(Path::new(HOME), None).unwrap();
    let derived = Path::new("/Users/test/Library/Developer/Xcode/DerivedData");
    let id = set.matches("DerivedData", derived, |_| false).unwrap();
    assert_eq!(set.label(id), "Xcode derived data");
    let elsewhere = Path::new("/Volumes/x/Library/Developer/Xcode/DerivedData");
    assert_eq!(set.matches("DerivedData", elsewhere, |_| false), None);
    let spaced = Path::new("/Users/test/Library/Developer/Xcode/iOS DeviceSupport");
    assert!(
        set.matches("iOS DeviceSupport", spaced, |_| false)
            .is_some()
    );
}

#[test]
fn contract_example_matches() {
    let set = set(CONTRACT_EXAMPLE);
    assert_eq!(set.rules().len(), 17);
    assert_eq!(label(&set, ".nuxt", &["package.json"]), Some("Nuxt cache"));
    assert_eq!(
        label(&set, "target", &["Cargo.toml"]),
        Some("Rust build output")
    );
}

#[test]
fn user_rule_with_same_match_and_sibling_replaces_the_label() {
    let set =
        set("[[rule]]\nlabel = \"Cargo output\"\nmatch = \"target\"\nsibling = \"Cargo.toml\"\n");
    assert_eq!(set.rules().len(), 16);
    assert_eq!(label(&set, "target", &["Cargo.toml"]), Some("Cargo output"));
    let rule = set.rules().iter().find(|r| r.pattern == "target").unwrap();
    assert!(rule.built_in);
}

#[test]
fn same_match_with_another_sibling_is_added() {
    let set =
        set("[[rule]]\nlabel = \"Maven output\"\nmatch = \"target\"\nsibling = \"pom.xml\"\n");
    assert_eq!(set.rules().len(), 17);
    assert_eq!(label(&set, "target", &["pom.xml"]), Some("Maven output"));
    assert_eq!(
        label(&set, "target", &["Cargo.toml"]),
        Some("Rust build output")
    );
}

#[test]
fn globs_match_on_the_name() {
    let set = set(
        "[[rule]]\nlabel = \"CMake build\"\nmatch = \"cmake-build-*\"\n\n[[rule]]\nlabel = \"Tmp\"\nmatch = \"tmp-?\"\n",
    );
    assert_eq!(label(&set, "cmake-build-debug", &[]), Some("CMake build"));
    assert_eq!(label(&set, "cmake-build-", &[]), Some("CMake build"));
    assert_eq!(label(&set, "cmake-build", &[]), None);
    assert_eq!(label(&set, "tmp-a", &[]), Some("Tmp"));
    assert_eq!(label(&set, "tmp-é", &[]), Some("Tmp"));
    assert_eq!(label(&set, "tmp-ab", &[]), None);
    assert_eq!(label(&set, "tmp-", &[]), None);
}

#[test]
fn glob_backtracks() {
    let set = set("[[rule]]\nlabel = \"G\"\nmatch = \"a*b*c\"\n");
    assert!(label(&set, "aXbXbXc", &[]).is_some());
    assert!(label(&set, "abc", &[]).is_some());
    assert!(label(&set, "aXbXbX", &[]).is_none());
}

#[test]
fn user_path_rule_matches_one_directory() {
    let set = set("[[rule]]\nlabel = \"Mine\"\nmatch = \"~/work/cache\"\n");
    let hit = Path::new("/Users/test/work/cache");
    assert_eq!(
        set.matches("cache", hit, |_| false).map(|id| set.label(id)),
        Some("Mine")
    );
    let other = Path::new("/Users/test/other/cache");
    assert_eq!(set.matches("cache", other, |_| false), None);
}

#[test]
fn missing_file_gives_the_builtin_set() {
    let dir = tempfile::tempdir().unwrap();
    let set = RuleSet::load(&dir.path().join("rules.toml")).unwrap();
    assert_eq!(set.rules().len(), 16);
}

#[test]
fn load_reads_the_file_and_reports_its_errors() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("rules.toml");
    std::fs::write(&file, CONTRACT_EXAMPLE).unwrap();
    assert_eq!(RuleSet::load(&file).unwrap().rules().len(), 17);
    std::fs::write(&file, "[[rule]]\nlabel = \"x\"\n").unwrap();
    assert_eq!(RuleSet::load(&file).unwrap_err().line, Some(1));
}

#[test]
fn syntax_error_has_a_line() {
    let e = err("[[rule]]\nlabel = \"x\"\nmatch = \n");
    assert_eq!(e.line, Some(3));
    assert!(!e.message.is_empty());
}

#[test]
fn unknown_key_names_the_key_and_line() {
    let e = err(
        "[[rule]]\nlabel = \"x\"\nmatch = \"a\"\n\n[[rule]]\nlabel = \"y\"\nmatch = \"b\"\nsiblings = \"c\"\n",
    );
    assert_eq!(e.line, Some(8));
    assert!(e.message.contains("`siblings`"), "{e}");
}

#[test]
fn unknown_top_level_key_is_an_error() {
    let e = err("\n\nrules = 1\n");
    assert_eq!(e.line, Some(3));
}

#[test]
fn missing_label_or_match_points_at_the_rule() {
    let e = err("[[rule]]\nlabel = \"ok\"\nmatch = \"a\"\n\n[[rule]]\nmatch = \"b\"\n");
    assert_eq!(e.line, Some(5));
    assert!(e.message.contains("`label`"), "{e}");
    let e = err("[[rule]]\nlabel = \"x\"\n");
    assert_eq!(e.line, Some(1));
    assert!(e.message.contains("`match`"), "{e}");
}

#[test]
fn wrong_types_and_bad_patterns_point_at_the_value() {
    let e = err("[[rule]]\nlabel = 3\nmatch = \"a\"\n");
    assert_eq!(e.line, Some(2));
    let e = err("[[rule]]\nlabel = \"x\"\nmatch = \"a/b\"\n");
    assert_eq!(e.line, Some(3));
    let e = err("[[rule]]\nlabel = \"x\"\nmatch = \"~/a*\"\n");
    assert_eq!(e.line, Some(3));
    let e = err("[[rule]]\nlabel = \"x\"\nmatch = \"a\"\nsibling = \"b/c\"\n");
    assert_eq!(e.line, Some(4));
}

#[test]
fn display_includes_the_line() {
    let e = err("[[rule]]\nlabel = \"x\"\n");
    assert!(e.to_string().starts_with("line 1: "), "{e}");
}

/// Prints the time of a million misses. Run with `--release` for the real figure.
#[test]
fn a_million_misses_are_fast() {
    let set = set(CONTRACT_EXAMPLE);
    let names: Vec<String> = (0..1000).map(|i| format!("directory-{i}")).collect();
    let path = Path::new("/Users/test/work/directory");
    let start = Instant::now();
    let mut hits = 0;
    for i in 0..1_000_000 {
        let name = &names[i % names.len()];
        hits += set.matches(name, path, |_| false).is_some() as usize;
    }
    println!("1M non-matching names: {:?}", start.elapsed());
    assert_eq!(hits, 0);
}
