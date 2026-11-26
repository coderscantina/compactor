//! Reclaimable rules: the file format, the built-in list and the matcher the scan calls per
//! directory. See `docs/contracts/rules.md`.
//!
//! The caller's rule: once [`RuleSet::matches`] returns a rule for a directory, the scan does not
//! look for more matches inside it. The matcher itself is stateless and does not enforce it. The
//! walker in `walk.rs` is that caller.

use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};

use toml_edit::{Document, Item, Table};

use crate::tree::RuleId;

const BUILTIN: &str = include_str!("rules/builtin.toml");
/// The file that marks a cache directory, see <https://bford.info/cachedir/>.
pub const CACHE_TAG: &str = "CACHEDIR.TAG";
/// The bytes a valid [`CACHE_TAG`] starts with.
pub const CACHE_TAG_SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// One rule as the user sees it in the rules list.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Rule {
    pub id: RuleId,
    pub label: String,
    /// A name, a glob on the name or a `~/` path, exactly as written in the file.
    pub pattern: String,
    /// A name that must exist next to the match.
    pub sibling: Option<String>,
    pub built_in: bool,
    /// The built-in rule that matches any directory holding a valid [`CACHE_TAG`]. Its pattern
    /// is the file's name.
    pub cache_tag: bool,
    /// `false` for a built-in rule a `[[disable]]` entry switched off.
    pub enabled: bool,
}

/// A rules file that can't be used. `line` is 1-based and absent for errors without a position,
/// like an unreadable file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct RulesError {
    pub line: Option<usize>,
    pub message: String,
}

impl fmt::Display for RulesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for RulesError {}

/// The built-in rules plus the user's, compiled for matching.
#[derive(Clone, Debug)]
pub struct RuleSet {
    rules: Vec<Rule>,
    /// Rules by exact name, and `~/` paths by their last component, in priority order.
    by_name: HashMap<Box<str>, Vec<Candidate>>,
    globs: Vec<(Box<str>, Candidate)>,
    cache_tag: Option<RuleId>,
}

#[derive(Clone, Debug)]
struct Candidate {
    id: RuleId,
    sibling: Option<Box<str>>,
    /// Set for `~/` rules: the parent of the one absolute path that matches. The name is the key.
    parent: Option<PathBuf>,
}

/// A rule as parsed, before it gets an id.
struct Parsed {
    label: String,
    pattern: String,
    sibling: Option<String>,
}

/// A rules file as parsed: its `[[rule]]` and its `[[disable]]` entries, with their lines.
#[derive(Default)]
struct File {
    rules: Vec<(usize, Parsed)>,
    disable: Vec<(usize, Parsed)>,
}

impl RuleSet {
    /// The built-in rules, with `~/` expanded to `$HOME`.
    pub fn builtin() -> RuleSet {
        RuleSet::new(&home_dir(), None).expect("the built-in rules parse")
    }

    /// The built-in rules plus the rules file at `user_file`. A missing file gives the built-in
    /// set. A file that can't be read or parsed is an error: the caller shows it and falls back
    /// to [`RuleSet::builtin`].
    pub fn load(user_file: &Path) -> Result<RuleSet, RulesError> {
        match std::fs::read_to_string(user_file) {
            Ok(text) => RuleSet::new(&home_dir(), Some(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(RuleSet::builtin()),
            Err(e) => Err(RulesError {
                line: None,
                message: format!("can't read {}: {e}", user_file.display()),
            }),
        }
    }

    /// Builds a set for an explicit home directory and optional user rules text.
    pub fn new(home: &Path, user: Option<&str>) -> Result<RuleSet, RulesError> {
        let mut rules: Vec<Rule> = Vec::new();
        add(&mut rules, parse(BUILTIN)?.rules, true)?;
        add(
            &mut rules,
            vec![(
                0,
                Parsed {
                    label: "Tagged cache".into(),
                    pattern: CACHE_TAG.into(),
                    sibling: None,
                },
            )],
            true,
        )?;
        if let Some(rule) = rules.last_mut() {
            rule.cache_tag = true;
        }
        if let Some(text) = user {
            let file = parse(text)?;
            add(&mut rules, file.rules, false)?;
            disable(&mut rules, file.disable)?;
        }

        let mut set = RuleSet {
            cache_tag: rules
                .iter()
                .find(|rule| rule.cache_tag && rule.enabled)
                .map(|rule| rule.id),
            rules,
            by_name: HashMap::new(),
            globs: Vec::new(),
        };
        // User rules go first, so their label wins where both match.
        let user_first = set
            .rules
            .iter()
            .filter(|r| !r.built_in)
            .chain(set.rules.iter().filter(|r| r.built_in))
            .filter(|r| r.enabled && !r.cache_tag);
        for rule in user_first {
            let sibling = rule.sibling.as_deref().map(Box::from);
            if let Some(rest) = rule.pattern.strip_prefix("~/") {
                let path = home.join(rest);
                let (Some(name), Some(parent)) =
                    (path.file_name().and_then(|n| n.to_str()), path.parent())
                else {
                    continue;
                };
                set.by_name.entry(name.into()).or_default().push(Candidate {
                    id: rule.id,
                    sibling,
                    parent: Some(parent.to_owned()),
                });
            } else if is_glob(&rule.pattern) {
                let candidate = Candidate {
                    id: rule.id,
                    sibling,
                    parent: None,
                };
                set.globs.push((rule.pattern.as_str().into(), candidate));
            } else {
                let candidate = Candidate {
                    id: rule.id,
                    sibling,
                    parent: None,
                };
                set.by_name
                    .entry(rule.pattern.as_str().into())
                    .or_default()
                    .push(candidate);
            }
        }
        Ok(set)
    }

    /// Every rule in id order: the built-in ones first, then the user's.
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    /// The rule with this id. `None` for an id of another set, such as a tag from before the
    /// rules file changed.
    pub fn rule(&self, id: RuleId) -> Option<&Rule> {
        self.rules.get(usize::from(id.0.get()) - 1)
    }

    pub fn label(&self, id: RuleId) -> Option<&str> {
        self.rule(id).map(|rule| rule.label.as_str())
    }

    /// The rule for directories that hold a valid [`CACHE_TAG`], unless it is switched off. A
    /// rule that matches the directory by name wins over it.
    pub fn cache_tag(&self) -> Option<RuleId> {
        self.cache_tag
    }

    /// The rule that marks the directory `name` in the directory `parent` as reclaimable, if any.
    ///
    /// - `name` is the directory's own name and `parent` the absolute path of the directory that
    ///   holds it. The caller doesn't build the directory's own path: a `~/` rule compares the
    ///   parent only after its name matched.
    /// - `has_sibling` answers whether the parent holds an entry of that name. It is called only
    ///   for a rule that needs a sibling and whose name already matched, so most directories
    ///   never touch it.
    ///
    /// Call it once per directory, never for files, and skip the directory's subtree on a match.
    /// If several rules match, a user rule wins over a built-in one, then the lower id, exact names before
    /// globs.
    pub fn matches(
        &self,
        name: &str,
        parent: &Path,
        has_sibling: impl Fn(&str) -> bool,
    ) -> Option<RuleId> {
        let fits = |c: &Candidate| {
            c.parent.as_deref().is_none_or(|p| p == parent)
                && c.sibling.as_deref().is_none_or(&has_sibling)
        };
        if let Some(found) = self
            .by_name
            .get(name)
            .and_then(|list| list.iter().find(|c| fits(c)))
        {
            return Some(found.id);
        }
        self.globs
            .iter()
            .find(|(glob, c)| glob_matches(glob, name) && fits(c))
            .map(|(_, c)| c.id)
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn is_glob(pattern: &str) -> bool {
    pattern.contains(['*', '?'])
}

/// Adds parsed rules, replacing the label of one with the same match and sibling.
fn add(
    rules: &mut Vec<Rule>,
    parsed: Vec<(usize, Parsed)>,
    built_in: bool,
) -> Result<(), RulesError> {
    for (line, p) in parsed {
        if let Some(existing) = rules
            .iter_mut()
            .find(|r| r.pattern == p.pattern && r.sibling == p.sibling)
        {
            existing.label = p.label;
            continue;
        }
        let id = u16::try_from(rules.len() + 1)
            .ok()
            .and_then(NonZeroU16::new)
            .ok_or(RulesError {
                line: Some(line),
                message: "too many rules".into(),
            })?;
        rules.push(Rule {
            id: RuleId(id),
            label: p.label,
            pattern: p.pattern,
            sibling: p.sibling,
            built_in,
            cache_tag: false,
            enabled: true,
        });
    }
    Ok(())
}

/// Switches off the built-in rules the `[[disable]]` entries name by match and sibling.
fn disable(rules: &mut [Rule], entries: Vec<(usize, Parsed)>) -> Result<(), RulesError> {
    for (line, p) in entries {
        let rule = rules
            .iter_mut()
            .find(|r| r.built_in && r.pattern == p.pattern && r.sibling == p.sibling)
            .ok_or_else(|| RulesError {
                line: Some(line),
                message: format!(
                    "no built-in rule has match `{}`{}",
                    p.pattern,
                    p.sibling
                        .as_deref()
                        .map(|s| format!(" and sibling `{s}`"))
                        .unwrap_or_default()
                ),
            })?;
        rule.enabled = false;
    }
    Ok(())
}

/// Parses a rules file into rules and disable entries with the line each starts on.
fn parse(text: &str) -> Result<File, RulesError> {
    let line_of = |offset: usize| text[..offset.min(text.len())].matches('\n').count() + 1;
    let error = |offset: Option<usize>, message: String| RulesError {
        line: offset.map(line_of),
        message,
    };

    let doc = Document::parse(text)
        .map_err(|e| error(e.span().map(|s| s.start), e.message().to_string()))?;

    let mut out = File::default();
    for (key, item) in doc.as_table() {
        let key_at = doc
            .as_table()
            .key(key)
            .and_then(|k| k.span())
            .map(|s| s.start);
        let (list, disabling) = match key {
            "rule" => (&mut out.rules, false),
            "disable" => (&mut out.disable, true),
            _ => {
                return Err(error(
                    key_at,
                    format!(
                        "unknown key `{key}`, rules go in [[rule]] tables and switched off built-in rules in [[disable]]"
                    ),
                ));
            }
        };
        let Some(tables) = item.as_array_of_tables() else {
            return Err(error(
                key_at,
                format!("`{key}` must be written as [[{key}]]"),
            ));
        };
        for table in tables {
            let at = table.span().map(|s| s.start);
            let parsed = parse_rule(table, &error, at, disabling)?;
            list.push((at.map_or(0, line_of), parsed));
        }
    }
    Ok(out)
}

/// Parses one `[[rule]]`, or with `disabling` one `[[disable]]`, which has no label.
fn parse_rule(
    table: &Table,
    error: &impl Fn(Option<usize>, String) -> RulesError,
    at: Option<usize>,
    disabling: bool,
) -> Result<Parsed, RulesError> {
    let string = |key: &str, item: &Item| -> Result<String, RulesError> {
        item.as_str().map(str::to_owned).ok_or_else(|| {
            error(
                item.span().map(|s| s.start),
                format!("`{key}` must be a string"),
            )
        })
    };

    let (mut label, mut pattern, mut sibling) = (None, None, None);
    for (key, item) in table {
        match key {
            "label" if !disabling => label = Some(string(key, item)?),
            "match" => pattern = Some((string(key, item)?, item.span().map(|s| s.start))),
            "sibling" => sibling = Some((string(key, item)?, item.span().map(|s| s.start))),
            _ => {
                let key_at = table.key(key).and_then(|k| k.span()).map(|s| s.start);
                let keys = if disabling {
                    "a [[disable]] entry has `match` and `sibling`"
                } else {
                    "a rule has `label`, `match` and `sibling`"
                };
                return Err(error(key_at, format!("unknown key `{key}`, {keys}")));
            }
        }
    }

    let label = match label.filter(|l| !l.is_empty()) {
        Some(label) => label,
        None if disabling => String::new(),
        None => return Err(error(at, "rule is missing `label`".into())),
    };
    let (pattern, pattern_at) =
        pattern.ok_or_else(|| error(at, "rule is missing `match`".into()))?;
    check_pattern(&pattern).map_err(|m| error(pattern_at, m))?;
    let sibling = match sibling {
        Some((s, at)) if s.is_empty() || s.contains('/') => {
            return Err(error(
                at,
                "`sibling` must be a single file or directory name".into(),
            ));
        }
        other => other.map(|(s, _)| s),
    };
    Ok(Parsed {
        label,
        pattern,
        sibling,
    })
}

fn check_pattern(pattern: &str) -> Result<(), String> {
    if let Some(rest) = pattern.strip_prefix("~/") {
        if rest.is_empty() || is_glob(rest) {
            return Err("a `~/` path names one directory and can't use `*` or `?`".into());
        }
    } else if pattern.is_empty() || pattern.contains('/') {
        return Err(
            "`match` is a directory name, a glob like `cmake-build-*` or a path starting with `~/`"
                .into(),
        );
    }
    Ok(())
}

/// `*` matches any run of characters and `?` exactly one, both on the whole name.
fn glob_matches(pattern: &str, name: &str) -> bool {
    let (p, n) = (pattern.as_bytes(), name.as_bytes());
    let (mut pi, mut ni) = (0, 0);
    // Where the last `*` sits in the pattern, and the name position it currently covers up to.
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        match p.get(pi) {
            Some(b'*') => {
                star = Some((pi, ni));
                pi += 1;
            }
            Some(b'?') => {
                // Step over one whole UTF-8 character.
                ni += utf8_len(n[ni]);
                pi += 1;
            }
            Some(&c) if c == n[ni] => {
                pi += 1;
                ni += 1;
            }
            _ => match star {
                Some((sp, sn)) => {
                    let next = sn + utf8_len(n[sn]);
                    star = Some((sp, next));
                    pi = sp + 1;
                    ni = next;
                }
                None => return false,
            },
        }
    }
    p[pi..].iter().all(|&c| c == b'*')
}

fn utf8_len(first: u8) -> usize {
    match first {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    }
}
