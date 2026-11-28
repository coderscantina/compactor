//! Go to path (Cmd+Shift+G): a field that takes a path, with `~` for the home folder and Tab
//! completing names from the scan. A path inside the scan opens the columns down to it, one
//! outside says so under the field. A relative path starts at the scan's root.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::text_field::TextField;
use compactor_scan::{EntryId, Tree};
use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Styled, Subscription, Window,
    div, px,
};

use super::ScanWindow;
use super::navigation;
use super::overlay::{self, Kind, Overlay};
use crate::actions::GoToPath;
use crate::material;
use crate::theme::{Palette as Colors, TEXT_SM};

/// Replaces a leading `~` with the home folder.
pub fn expand(text: &str, home: &Path) -> PathBuf {
    match text.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(text),
    }
}

/// What the field should read instead of `text`, when a path that starts with `/` or `~` was
/// typed or pasted right after the untouched `prefill`: that path alone, so it starts over as
/// in a shell.
pub fn restart<'a>(prefill: &str, text: &'a str) -> Option<&'a str> {
    let typed = text.strip_prefix(prefill)?;
    let starts_over = typed.starts_with('/') || typed == "~" || typed.starts_with("~/");
    (!prefill.is_empty() && starts_over).then_some(typed)
}

/// `path` with the home folder written as `~`.
pub fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Why a path has no entry in the scan.
#[derive(Debug, PartialEq, Eq)]
pub enum Miss {
    /// The path is not below the scan's root.
    Outside,
    /// The scan has no entry `name` in `folder`.
    Missing { folder: PathBuf, name: String },
}

/// The components of a path without `.`, with `..` applied.
fn normal(path: &Path) -> Vec<&OsStr> {
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => parts.push(name),
            Component::ParentDir => {
                parts.pop();
            }
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    parts
}

/// A child of `dir` by name: the exact name, or else one that differs only in case, as APFS
/// usually doesn't tell them apart.
fn child(tree: &Tree, dir: EntryId, name: &OsStr) -> Option<EntryId> {
    let mut folded = None;
    let lower = name.to_string_lossy().to_lowercase();
    for id in tree.children(dir) {
        let entry = tree.entry(id)?;
        if entry.name() == name {
            return Some(id);
        }
        if folded.is_none() && entry.name().to_string_lossy().to_lowercase() == lower {
            folded = Some(id);
        }
    }
    folded
}

/// `path` with its longest existing ancestor made canonical, so `/tmp/x` reads as
/// `/private/tmp/x` whether or not `x` exists. The scan's own root is canonical.
fn canonical_prefix(path: &Path) -> PathBuf {
    let lexical: PathBuf = std::iter::once(OsStr::new("/"))
        .chain(normal(path))
        .collect();
    let mut tail = Vec::new();
    let mut head = lexical.as_path();
    loop {
        if let Ok(real) = head.canonicalize() {
            return tail.iter().rev().fold(real, |path, name| path.join(name));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name);
                head = parent;
            }
            _ => return lexical,
        }
    }
}

/// The entry at `path`. A relative path starts at the scan's root. A path that reads as outside
/// the root is tried again with its existing part canonical, for firmlinked spellings such as
/// `/tmp`, `/var` and `/etc`.
pub fn resolve(tree: &Tree, path: &Path) -> Result<EntryId, Miss> {
    let root_path = tree.path(tree.root()).unwrap_or_default();
    let root_parts = normal(&root_path);
    let mut full = root_path.join(path);
    if !normal(&full).starts_with(&root_parts) {
        full = canonical_prefix(&full);
    }
    let parts = normal(&full);
    if !parts.starts_with(&root_parts) {
        return Err(Miss::Outside);
    }
    let mut id = tree.root();
    let mut folder = root_path.clone();
    for name in &parts[root_parts.len()..] {
        id = child(tree, id, name).ok_or_else(|| Miss::Missing {
            folder: folder.clone(),
            name: name.to_string_lossy().into_owned(),
        })?;
        folder.push(name);
    }
    Ok(id)
}

/// The text after Tab, and the names it could still become when more than one fits.
#[derive(Debug, PartialEq, Eq)]
pub struct Completion {
    pub text: String,
    pub candidates: Vec<Candidate>,
}

/// A name the text could still become, with whether it is a folder for its icon.
#[derive(Debug, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub folder: bool,
}

/// Completes the last part of `text` from the names in its folder. `None` when the folder isn't
/// in the scan or nothing starts with that part.
pub fn complete(tree: &Tree, text: &str, home: &Path) -> Option<Completion> {
    if text == "~" {
        return Some(Completion {
            text: "~/".into(),
            candidates: Vec::new(),
        });
    }
    let (head, partial) = match text.rfind('/') {
        Some(slash) => text.split_at(slash + 1),
        None => ("", text),
    };
    let dir = resolve(tree, &expand(head, home)).ok()?;
    let lower = partial.to_lowercase();
    let mut names: Vec<(String, EntryId)> = tree
        .children(dir)
        .filter_map(|id| {
            let name = tree.entry(id)?.name().to_string_lossy().into_owned();
            name.to_lowercase()
                .starts_with(&lower)
                .then_some((name, id))
        })
        .collect();
    names.sort_by_key(|(name, _)| name.to_lowercase());
    let completed = match names.as_slice() {
        [] => return None,
        [(name, id)] if navigation::opens(tree, *id) => format!("{name}/"),
        [(name, _)] => name.clone(),
        [(first, _), rest @ ..] => {
            let mut prefix: Vec<char> = first.chars().collect();
            for (name, _) in rest {
                let common = prefix
                    .iter()
                    .zip(name.chars())
                    .take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
                    .count();
                prefix.truncate(common);
            }
            let prefix: String = prefix.into_iter().collect();
            if prefix.chars().count() > partial.chars().count() {
                prefix
            } else {
                partial.to_string()
            }
        }
    };
    Some(Completion {
        text: format!("{head}{completed}"),
        candidates: if names.len() > 1 {
            names
                .into_iter()
                .map(|(name, id)| Candidate {
                    folder: tree
                        .entry(id)
                        .is_some_and(|entry| entry.kind() == compactor_scan::Kind::Directory),
                    name,
                })
                .collect()
        } else {
            Vec::new()
        },
    })
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// Candidates listed under the field after an ambiguous Tab.
const CANDIDATES: usize = 8;

pub(super) struct GoTo {
    pub(super) input: Entity<TextField>,
    /// What the field opened with, until the first edit.
    pub(super) prefill: Option<String>,
    /// A folder outside this scan that Enter was pressed on. A second Enter scans it.
    outside: Option<PathBuf>,
    error: Option<String>,
    /// The message is an offer, such as scanning a folder outside this scan, not a failure.
    offer: bool,
    candidates: Vec<Candidate>,
    _field: Subscription,
}

impl GoTo {
    /// After an edit to `text`. Returns what the field should read instead, when the edit
    /// starts a new path right after the prefill.
    pub(super) fn edited(&mut self, text: &str) -> Option<String> {
        self.error = None;
        self.offer = false;
        self.outside = None;
        self.candidates.clear();
        let prefill = self.prefill.take()?;
        restart(&prefill, text).map(str::to_owned)
    }

    pub(super) fn describe(&self, cx: &App) -> String {
        format!(
            " overlay=goto text={:?} error={:?} candidates={}",
            overlay::text(&self.input, cx),
            self.error.as_deref().unwrap_or(""),
            self.candidates
                .iter()
                .map(|candidate| candidate.name.as_str())
                .collect::<Vec<_>>()
                .join(","),
        )
    }

    pub(super) fn render(&self, colors: &Colors) -> Option<AnyElement> {
        if let Some(error) = &self.error {
            let ink = if self.offer {
                colors.muted
            } else {
                colors.danger
            };
            return Some(overlay::note(error.clone(), ink).into_any_element());
        }
        if self.candidates.is_empty() {
            return None;
        }
        let more = self.candidates.len().saturating_sub(CANDIDATES);
        Some(
            div()
                .py(px(6.))
                .text_size(TEXT_SM)
                .text_color(colors.muted)
                .children(self.candidates.iter().take(CANDIDATES).map(|candidate| {
                    div()
                        .px(px(16.))
                        .py(px(3.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .children(material::entry(&candidate.name, candidate.folder).render(colors))
                        .child(div().min_w_0().truncate().child(candidate.name.clone()))
                }))
                .children((more > 0).then(|| {
                    div()
                        .px(px(16.))
                        .py(px(3.))
                        .text_color(colors.faint)
                        .child(format!("and {more} more"))
                }))
                .into_any_element(),
        )
    }
}

impl ScanWindow {
    fn goto_mut(&mut self) -> Option<&mut GoTo> {
        match &mut self.overlay {
            Some(Overlay {
                kind: Kind::GoTo(goto),
                ..
            }) => Some(goto),
            _ => None,
        }
    }

    pub(super) fn go_to_path(&mut self, _: &GoToPath, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(goto) = self.goto_mut() {
            let input = goto.input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        // Starts at the focused column's folder, ready for Tab.
        let start = {
            let tree = self.scan.read();
            tree.path(self.navigator.active_column().dir())
                .map(|path| {
                    let text = tilde(&path, &home());
                    if text.ends_with('/') {
                        text
                    } else {
                        format!("{text}/")
                    }
                })
                .unwrap_or_default()
        };
        let (input, field) = overlay::field("A path, such as ~/Library/Caches", &start, window, cx);
        let goto = GoTo {
            input,
            prefill: Some(start),
            outside: None,
            error: None,
            offer: false,
            candidates: Vec::new(),
            _field: field,
        };
        self.open_overlay(Kind::GoTo(goto), window, cx);
    }

    pub(super) fn complete_typed_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(goto) = self.goto_mut() else {
            return;
        };
        let input = goto.input.clone();
        let text = overlay::text(&input, cx);
        let completion = complete(&self.scan.read(), &text, &home());
        let Some(goto) = self.goto_mut() else {
            return;
        };
        match completion {
            Some(completion) => {
                goto.error = None;
                goto.candidates = completion.candidates;
                if completion.text != text {
                    input.update(cx, |input, cx| {
                        input.set_value(&completion.text, window, cx)
                    });
                }
            }
            None => goto.error = Some("No name in the scan starts like that".into()),
        }
        cx.notify();
    }

    pub(super) fn go_to_typed_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(goto) = self.goto_mut() else {
            return;
        };
        let text = overlay::text(&goto.input, cx);
        let pending = goto.outside.take();
        if text.trim().is_empty() {
            return;
        }
        let home = home();
        let typed = expand(text.trim(), &home);
        // A relative path starts at the scan's root, as it does when it resolves.
        let target = {
            let tree = self.scan.read();
            tree.path(tree.root()).unwrap_or_default().join(&typed)
        };
        // The second Enter on a folder outside this scan.
        if let Some(folder) = pending {
            match crate::scan(&folder, cx) {
                Ok(()) => {
                    self.close_overlay(window, cx);
                }
                Err(error) => {
                    if let Some(goto) = self.goto_mut() {
                        goto.offer = false;
                        goto.error = Some(format!("{} can't be scanned: {error}", typed.display()));
                    }
                    cx.notify();
                }
            }
            return;
        }
        let mut outside = None;
        let found = {
            let tree = self.scan.read();
            resolve(&tree, &typed).map_err(|miss| match miss {
                Miss::Outside if target.is_dir() => {
                    outside = Some(target.clone());
                    format!(
                        "Outside this scan of {}. Enter scans it in a new window.",
                        tilde(&tree.path(tree.root()).unwrap_or_default(), &home)
                    )
                }
                Miss::Outside => format!(
                    "Outside this scan of {}",
                    tilde(&tree.path(tree.root()).unwrap_or_default(), &home)
                ),
                Miss::Missing { folder, name } => {
                    format!(
                        "The scan has nothing named {name:?} in {}",
                        tilde(&folder, &home)
                    )
                }
            })
        };
        match found {
            Ok(id) => {
                self.close_overlay_to_columns(window, cx);
                self.navigate_to(id, cx);
            }
            Err(error) => {
                if let Some(goto) = self.goto_mut() {
                    goto.error = Some(error);
                    goto.offer = outside.is_some();
                    goto.outside = outside;
                    goto.candidates.clear();
                }
                cx.notify();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use compactor_scan::TreeBuilder;

    use super::*;

    fn sample() -> Tree {
        TreeBuilder::new("/Users/me")
            .file("Library/Caches/com.apple.x/data", 10, 10)
            .file("Library/Caches/Homebrew/a.tar", 20, 20)
            .file("Library/Containers/c", 5, 5)
            .file("Development/compactor/target/debug/app", 40, 40)
            .file("notes.txt", 1, 1)
            .build()
    }

    const HOME: &str = "/Users/me";

    fn path_of(tree: &Tree, id: EntryId) -> String {
        tree.path(id).unwrap().display().to_string()
    }

    #[test]
    fn a_path_typed_right_after_the_prefill_starts_over() {
        assert_eq!(restart("~/Development/", "~/Development//"), Some("/"));
        assert_eq!(restart("~/Development/", "~/Development/~"), Some("~"));
        assert_eq!(
            restart("~/Development/", "~/Development//etc/hosts"),
            Some("/etc/hosts")
        );
        assert_eq!(restart("~/Development/", "~/Development/~/x"), Some("~/x"));
        assert_eq!(restart("~/Development/", "~/Development/~tmp"), None);
        assert_eq!(restart("~/Development/", "~/Development/a"), None);
        // Later in the path both are ordinary characters, so a folder named `~` resolves.
        assert_eq!(restart("~/Development/", "~/Development/a/~"), None);
        assert_eq!(restart("", "/"), None);
    }

    #[test]
    fn a_nested_path_resolves_with_or_without_a_tilde() {
        let tree = sample();
        let home = Path::new(HOME);
        for text in [
            "~/Development/compactor/target/debug",
            "/Users/me/Development/compactor/target/debug/",
            "Development/./compactor/target/debug",
            "~/development/Compactor/target/debug",
        ] {
            let id = resolve(&tree, &expand(text, home)).unwrap();
            assert_eq!(
                path_of(&tree, id),
                "/Users/me/Development/compactor/target/debug",
                "{text}"
            );
        }
        assert_eq!(resolve(&tree, &expand("~", home)), Ok(tree.root()));
    }

    #[test]
    fn says_when_a_path_is_outside_or_missing() {
        let tree = sample();
        let home = Path::new(HOME);
        assert_eq!(
            resolve(&tree, Path::new("/Applications")),
            Err(Miss::Outside)
        );
        assert_eq!(
            resolve(&tree, Path::new("/Users/meagain")),
            Err(Miss::Outside)
        );
        assert_eq!(resolve(&tree, &expand("~/..", home)), Err(Miss::Outside));
        assert_eq!(
            resolve(&tree, &expand("~/Library/Nope/x", home)),
            Err(Miss::Missing {
                folder: PathBuf::from("/Users/me/Library"),
                name: "Nope".into()
            })
        );
    }

    #[test]
    fn firmlinked_spellings_find_the_canonical_scan() {
        for (typed, root) in [
            ("/tmp", "/private/tmp"),
            ("/var/log", "/private/var/log"),
            ("/etc", "/private/etc"),
        ] {
            let tree = TreeBuilder::new(root).file("a/b.txt", 1, 1).build();
            let id = resolve(&tree, Path::new(&format!("{typed}/a"))).unwrap();
            assert_eq!(path_of(&tree, id), format!("{root}/a"), "{typed}");
            let done = complete(&tree, &format!("{typed}/a/"), Path::new(HOME)).unwrap();
            assert_eq!(done.text, format!("{typed}/a/b.txt"));
        }
    }

    #[test]
    fn tab_completes_names_from_the_scan() {
        let tree = sample();
        let home = Path::new(HOME);
        let complete = |text: &str| complete(&tree, text, home);
        assert_eq!(complete("~").unwrap().text, "~/");
        // One match: the whole name, with a slash for a folder.
        assert_eq!(complete("~/Dev").unwrap().text, "~/Development/");
        assert_eq!(complete("~/no").unwrap().text, "~/notes.txt");
        // Several: as far as they agree, ignoring case, and the names to choose from.
        assert_eq!(
            complete("~/Library/C"),
            Some(Completion {
                text: "~/Library/C".into(),
                candidates: vec![
                    Candidate {
                        name: "Caches".into(),
                        folder: true
                    },
                    Candidate {
                        name: "Containers".into(),
                        folder: true
                    },
                ],
            })
        );
        assert_eq!(
            complete("~/Library/Caches/")
                .unwrap()
                .candidates
                .iter()
                .map(|candidate| candidate.name.as_str())
                .collect::<Vec<_>>(),
            ["com.apple.x", "Homebrew"]
        );
        assert_eq!(
            complete("~/Library/caches/h").unwrap().text,
            "~/Library/caches/Homebrew/"
        );
        assert_eq!(
            complete("/Users/me/Lib").unwrap().text,
            "/Users/me/Library/"
        );
        assert_eq!(complete("~/zzz"), None);
        assert_eq!(complete("/Applications/"), None);
    }
}
