//! Reclaimable folders in the scan window: the rules file, the tag on matched rows, the lens that
//! lists every match by size (Cmd+L), the largest files lens beside it (Cmd+Shift+L), the
//! built-in rules view, and the strip that reports a broken rules file. Rules are matched by the scanner, see `docs/contracts/rules.md`.
//!
//! The rules file is `~/.config/compactor/rules.toml`, or the path in `COMPACTOR_RULES_FILE`. It
//! is read at the start of every scan and rescan. A file that doesn't parse is reported in the
//! window and the scan runs with the built-in rules.
//!
//! The lens marks items into the basket through a [`LensMarker`], registered with
//! [`ScanWindow::set_lens_marker`]. Until one is, its mark keys show as disabled.

mod lens;
mod rules_view;

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;

use compactor_scan::{Entry, EntryId, RuleSet, RulesError, Scan, Tree};
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, InteractiveElement, ParentElement, Rgba,
    StatefulInteractiveElement, Styled, Window, actions, div, px,
};

use crate::actions::ReclaimableLens;
use crate::scan_window::{Decoration, ScanWindow, Tag};
use crate::theme::{Palette, TEXT_SM};
use crate::ui;

actions!(
    compactor,
    [
        MarkAllReclaimable,
        ShowBuiltinRules,
        OpenRulesFile,
        LargestFiles,
        CycleAgeFilter
    ]
);

/// The key context of the lens, inside the columns context so the column keys move in it.
pub const LENS: &str = "Lens";

/// What a user rules file starts as: the contract's example, commented out.
const EXAMPLE: &str = r#"# Compactor reclaimable rules. Each [[rule]] tags the folders it matches in the scan, and
# Cmd+L lists them by size. These rules are added to the built-in ones.
#
#   label    what the tag says
#   match    a folder name, a glob on the name such as "cmake-build-*", or a path starting
#            with ~/ for one folder
#   sibling  optional: a file or folder name that must sit next to the match
#
# Remove the # in front of a rule to use it. The file is read at every scan and rescan.

# [[rule]]
# label   = "Rust build output"
# match   = "target"
# sibling = "Cargo.toml"

# [[rule]]
# label = "Nuxt cache"
# match = ".nuxt"

# A [[disable]] entry switches off the built-in rule with the same match and sibling.

# [[disable]]
# match   = "vendor"
# sibling = "composer.json"
"#;

/// Marks lens items into the basket, which implements it.
pub trait LensMarker {
    /// Adds the entry to the basket, set to delete permanently when `permanent`, as items of the
    /// reclaimable lens are. The lens calls it only for entries that aren't marked yet.
    fn mark(&self, tree: &Tree, id: EntryId, permanent: bool, cx: &mut App);
    /// Takes a marked item out of the basket.
    fn unmark(&self, path: &Path, cx: &mut App);
    /// Whether the basket holds `path`, as an item or inside one.
    fn is_marked(&self, path: &Path, cx: &App) -> bool;
}

/// The user's rules file: `COMPACTOR_RULES_FILE`, or `~/.config/compactor/rules.toml`.
pub fn rules_file() -> PathBuf {
    if let Some(path) = std::env::var_os("COMPACTOR_RULES_FILE") {
        return path.into();
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".config/compactor/rules.toml")
}

/// A path with the home folder written as `~`.
fn tilde(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// What the window shows over the columns.
enum Overlay {
    Lens(lens::Lens),
    Rules(rules_view::RulesView),
}

/// The rules of one scan window and its reclaimable views.
pub struct Reclaimable {
    rules: Arc<RuleSet>,
    /// The rules file's error from the last load, until dismissed.
    error: Option<RulesError>,
    overlay: Option<Overlay>,
    marker: Option<Rc<dyn LensMarker>>,
}

impl Reclaimable {
    /// Reads the rules file, falling back to the built-in rules on an error.
    pub fn load() -> Reclaimable {
        let mut this = Reclaimable {
            rules: Arc::new(RuleSet::builtin()),
            error: None,
            overlay: None,
            marker: None,
        };
        this.read();
        this
    }

    pub fn rules(&self) -> Arc<RuleSet> {
        Arc::clone(&self.rules)
    }

    /// Reads the rules file again and hands the result to the scan's next jobs.
    pub fn reload(&mut self, scan: &mut Scan) {
        self.read();
        scan.set_rules(Some(self.rules()));
    }

    /// Marks any open lens as stale after the tree changed outside a scan.
    pub(crate) fn invalidate_lens(&mut self) {
        if let Some(Overlay::Lens(lens)) = &mut self.overlay {
            lens.invalidate();
        }
    }

    fn read(&mut self) {
        match RuleSet::load(&rules_file()) {
            Ok(rules) => {
                self.rules = Arc::new(rules);
                self.error = None;
            }
            Err(error) => {
                self.rules = Arc::new(RuleSet::builtin());
                self.error = Some(error);
            }
        }
    }
}

/// The tag decorator: a matched folder shows its rule's label.
pub fn tag(entry: Entry<'_>, decoration: &mut Decoration, _: &App) {
    if let Some(label) = entry.rule_label() {
        decoration.tags.push(Tag {
            label: label.to_owned().into(),
        });
    }
}

/// Writes the commented example to `path` unless a file is there, creating its folder.
fn create_rules_file(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => io::Write::write_all(&mut file, EXAMPLE.as_bytes()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

impl ScanWindow {
    /// Lets the lens mark items into the basket. Until a marker is registered, the lens shows
    /// its mark keys as disabled.
    pub fn set_lens_marker(&mut self, marker: Rc<dyn LensMarker>, cx: &mut Context<Self>) {
        self.reclaimable.marker = Some(marker);
        cx.notify();
    }

    /// The focus of the lens or the rules view, when one covers the columns.
    pub(crate) fn lens_focus(&self) -> Option<&FocusHandle> {
        match &self.reclaimable.overlay {
            Some(Overlay::Lens(lens)) => Some(&lens.focus),
            Some(Overlay::Rules(view)) => Some(&view.focus),
            None => None,
        }
    }

    /// Whether the lens or the rules view covers the columns.
    pub fn lens_open(&self) -> bool {
        self.reclaimable.overlay.is_some()
    }

    pub(crate) fn toggle_lens(
        &mut self,
        _: &ReclaimableLens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_lens_kind(lens::LensKind::Reclaimable, window, cx);
    }

    pub(crate) fn toggle_files(
        &mut self,
        _: &LargestFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_lens_kind(lens::LensKind::Files, window, cx);
    }

    /// Opens the lens of this kind, or closes it when it is open.
    fn toggle_lens_kind(
        &mut self,
        kind: lens::LensKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(&self.reclaimable.overlay, Some(Overlay::Lens(lens)) if lens.kind == kind) {
            self.close_lens(window, cx);
            return;
        }
        let lens = lens::Lens::new(kind, cx);
        self.drop_overlay(cx);
        window.focus(&lens.focus, cx);
        self.reclaimable.overlay = Some(Overlay::Lens(lens));
        cx.notify();
    }

    pub(crate) fn show_rules(
        &mut self,
        _: &ShowBuiltinRules,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = rules_view::RulesView::new(cx);
        self.drop_overlay(cx);
        window.focus(&view.focus, cx);
        self.reclaimable.overlay = Some(Overlay::Rules(view));
        cx.notify();
    }

    pub(crate) fn open_rules_file(
        &mut self,
        _: &OpenRulesFile,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = rules_file();
        let opened = create_rules_file(&path).and_then(|()| {
            let status = Command::new("/usr/bin/open")
                .arg("-t")
                .arg(&path)
                .status()?;
            if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("open exited with {status}")))
            }
        });
        if let Err(error) = opened {
            self.reclaimable.error = Some(RulesError {
                line: None,
                message: format!("can't open {}: {error}", path.display()),
            });
        }
        cx.notify();
    }

    /// Closes the lens or the rules view and focuses the columns. `false` when neither was open.
    pub(crate) fn close_lens(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.reclaimable.overlay.take().is_none() {
            return false;
        }
        window.focus(self.columns_focus(), cx);
        cx.notify();
        true
    }

    fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        self.reclaimable.error = None;
        cx.notify();
    }
}

/// The lens or the rules view, when one is open, in place of the columns.
pub(crate) fn overlay(
    this: &mut ScanWindow,
    palette: &Palette,
    cx: &mut Context<ScanWindow>,
) -> Option<AnyElement> {
    match this.reclaimable.overlay {
        Some(Overlay::Lens(_)) => Some(lens::render(this, palette, cx)),
        Some(Overlay::Rules(_)) => Some(rules_view::render(this, palette, cx)),
        None => None,
    }
}

/// The quiet strip that reports a rules file the scan couldn't use.
pub(crate) fn error_strip(
    this: &ScanWindow,
    palette: &Palette,
    cx: &mut Context<ScanWindow>,
) -> Option<Div> {
    let error = this.reclaimable.error.as_ref()?;
    let tint = |alpha: f32| Rgba {
        a: alpha,
        ..palette.danger
    };
    let button = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .flex_none()
            .px(px(6.))
            .h(px(22.))
            .flex()
            .items_center()
            .rounded(px(4.))
            .text_color(palette.text)
            .hover(|style| style.bg(palette.hover))
            .child(label)
    };
    Some(
        div()
            .h(px(32.))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .bg(tint(0.08))
            .border_t_1()
            .border_color(tint(0.3))
            .text_size(TEXT_SM)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.text)
                    .child(format!(
                        "Rules file not used, {error}. Scanning with the built-in rules."
                    )),
            )
            .child(button("open-rules-file", "Open rules file").on_click(
                cx.listener(|this, _, window, cx| this.open_rules_file(&OpenRulesFile, window, cx)),
            ))
            .child(
                button("dismiss-rules-error", "Dismiss")
                    .on_click(cx.listener(|this, _, _, cx| this.dismiss_error(cx))),
            ),
    )
}

/// A key hint that is greyed out while its action can't run.
fn key_hint(keys: &'static str, label: &'static str, enabled: bool, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .opacity(if enabled { 1. } else { 0.45 })
        .child(ui::kbd(keys, palette))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_created_file_parses_and_uncommented_adds_the_example() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/compactor/rules.toml");
        create_rules_file(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let builtin = RuleSet::builtin().rules().len();
        assert_eq!(RuleSet::load(&path).unwrap().rules().len(), builtin);

        let uncommented: String = text
            .lines()
            .filter_map(|line| line.strip_prefix("# "))
            .filter(|line| line.starts_with("[[") || line.contains(" = "))
            .map(|line| format!("{line}\n"))
            .collect();
        let rules = RuleSet::new(Path::new("/Users/test"), Some(&uncommented)).unwrap();
        assert_eq!(rules.rules().len(), builtin + 1);
        assert_eq!(rules.rules().iter().filter(|rule| !rule.enabled).count(), 1);

        std::fs::write(&path, "kept").unwrap();
        create_rules_file(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept");
    }
}
