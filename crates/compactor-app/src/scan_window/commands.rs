//! The actions on the selection: Quick Look, reveal in Finder, open in terminal, copy the path,
//! copy a summary of the column, and Esc closing the topmost thing. While the lens is open they
//! act on its selected row.

use std::path::PathBuf;

use compactor_scan::{EntryId, Kind, SizeMode, State, Tree};
use gpui::{AppContext, ClipboardItem, Context, Window};

use super::ScanWindow;
use super::navigation::{Column, NOT_ACCOUNTED_FOR, Row};
use crate::actions::{
    CopyColumnSummary, CopyPath, Dismiss, OpenInTerminal, QuickLook, RevealInFinder,
};
use crate::format;
use crate::platform::{finder, quick_look, terminal};

/// The focused column as text: one `size<TAB>name` line per row in the window's size mode, then
/// the folder's total. A filtered column lists its shown rows and still the whole total.
pub fn summary(tree: &Tree, column: &Column, mode: SizeMode) -> String {
    let mut text = String::new();
    for index in 0..column.len() {
        let (size, name) = match column.row(index) {
            Some(Row::Entry(id)) => {
                let Some(entry) = tree.entry(id) else {
                    continue;
                };
                let size = match entry.state() {
                    State::Ok | State::Linked | State::Cloned => format::size(entry.size(mode)),
                    State::Blocked | State::OtherVolume => "–".to_string(),
                };
                (size, entry.name().to_string_lossy().into_owned())
            }
            Some(Row::NotAccountedFor) => (
                format::size(column.not_accounted_for().unwrap_or(0)),
                NOT_ACCOUNTED_FOR.to_string(),
            ),
            None => continue,
        };
        text.push_str(&format!("{size}\t{name}\n"));
    }
    let total = tree.entry(column.dir()).map_or(0, |dir| dir.size(mode))
        + column.not_accounted_for().unwrap_or(0);
    text.push_str(&format!("{}\tTotal\n", format::size(total)));
    text
}

impl ScanWindow {
    /// The entry the actions on the selection act on: the lens's row while the lens is open,
    /// else the focused column's.
    pub(super) fn acting_entry(&self) -> Option<EntryId> {
        if self.lens_open() {
            self.lens_selected()
        } else {
            self.selected_entry()
        }
    }

    fn selected_path(&self) -> Option<PathBuf> {
        self.scan.read().path(self.acting_entry()?)
    }

    /// Moves an open Quick Look panel along with the selection. Called every frame.
    pub(super) fn quick_look_follow(&self) {
        if quick_look::is_open() {
            quick_look::follow(self.selected_path().as_deref());
        }
    }

    pub(super) fn quick_look(&mut self, _: &QuickLook, _: &mut Window, _: &mut Context<Self>) {
        if let Some(path) = self.selected_path() {
            quick_look::toggle(&path);
        }
    }

    pub(super) fn reveal_in_finder(
        &mut self,
        _: &RevealInFinder,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        if let Some(path) = self.selected_path() {
            finder::reveal(&path);
        }
    }

    /// Opens the terminal at the selected folder, or at a file's folder.
    pub(super) fn open_in_terminal(
        &mut self,
        _: &OpenInTerminal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let folder = {
            let tree = self.scan.read();
            self.acting_entry().and_then(|id| {
                let entry = tree.entry(id)?;
                match entry.kind() {
                    Kind::Directory => tree.path(id),
                    _ => tree.path(entry.parent()?),
                }
            })
        };
        let Some(folder) = folder else {
            return;
        };
        let app = crate::prefs::terminal_app(cx).to_owned();
        let asked = window.window_handle();
        cx.spawn(async move |_, cx| {
            let name = app.clone();
            let opened = cx
                .background_spawn(async move { terminal::open(&name, &folder) })
                .await;
            if !opened {
                cx.update(|cx| {
                    crate::tell_in(
                        Some(asked),
                        &format!("{app} didn't open"),
                        "Check the terminal app's name in the settings.",
                        cx,
                    )
                });
            }
        })
        .detach();
    }

    pub(super) fn copy_path(&mut self, _: &CopyPath, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = self.selected_path() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                path.to_string_lossy().into_owned(),
            ));
        }
    }

    pub(super) fn copy_column_summary(
        &mut self,
        _: &CopyColumnSummary,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = summary(
            &self.scan.read(),
            self.navigator.active_column(),
            self.size_mode(),
        );
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    /// Esc closes the topmost thing: the keys card, the palette, find or go to path, then the
    /// lens or the rules view, then the focused column's filter. The lens covers the columns, so
    /// while it is open it is above their filter. The basket's dialogs take Esc before any of
    /// these.
    pub(super) fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_keys(window, cx)
            || self.close_overlay(window, cx)
            || self.close_lens(window, cx)
            || self.clear_filter(window, cx)
        {
            return;
        }
        cx.propagate();
    }
}

#[cfg(test)]
mod tests {
    use compactor_scan::TreeBuilder;

    use super::*;
    use crate::scan_window::Navigator;

    #[test]
    fn the_summary_lists_the_rows_by_size_and_the_total() {
        let tree = TreeBuilder::new("/r")
            .file("big/a", 2_500_000, 2_000_000)
            .file("small", 1_200, 900)
            .blocked("locked")
            .build();
        let navigator = Navigator::new(&tree, SizeMode::Disk);
        let column = &navigator.columns()[0];
        assert_eq!(
            summary(&tree, column, SizeMode::Disk),
            "2.5 MB\tbig\n1.2 KB\tsmall\n–\tlocked\n2.5 MB\tTotal\n"
        );
        assert_eq!(
            summary(&tree, column, SizeMode::Logical),
            "2.0 MB\tbig\n900 bytes\tsmall\n–\tlocked\n2.0 MB\tTotal\n"
        );
    }

    #[test]
    fn a_filtered_summary_keeps_the_whole_total() {
        let tree = TreeBuilder::new("/r")
            .file("Alpha", 3_000, 3_000)
            .file("beta", 2_000, 2_000)
            .file("alphabet", 1_000, 1_000)
            .build();
        let mut navigator = Navigator::new(&tree, SizeMode::Disk);
        navigator.set_filter(&tree, Some("ALPH"));
        assert_eq!(
            summary(&tree, &navigator.columns()[0], SizeMode::Disk),
            "3.0 KB\tAlpha\n1.0 KB\talphabet\n6.0 KB\tTotal\n"
        );
    }
}
