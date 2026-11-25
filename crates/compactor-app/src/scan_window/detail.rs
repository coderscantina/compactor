//! The left of the bottom strip: what no row and no header shows, the selection's item count and
//! modified date, of the lens's row while the lens is open. The date is read on demand for the
//! selection only, off the main thread.

use compactor_scan::{EntryId, Kind, State, Tree};
use gpui::{AppContext, Context, Div, ParentElement, SharedString, Styled, Task, div};

use super::{Row, ScanWindow};
use crate::format;
use crate::theme::{Palette, TEXT_SM};
use crate::ui;

/// The modified date of the selected entry, once read.
#[derive(Default)]
pub(super) struct Detail {
    id: Option<EntryId>,
    modified: Option<SharedString>,
    read: Option<Task<()>>,
}

/// Starts reading the selection's modified date when the selection changed.
pub(super) fn request(this: &mut ScanWindow, cx: &mut Context<ScanWindow>) {
    let selected = this.acting_entry();
    if this.detail.id == selected && (selected.is_none() || this.detail.read.is_some()) {
        return;
    }
    this.detail = Detail {
        id: selected,
        ..Detail::default()
    };
    let Some(id) = selected else {
        return;
    };
    let Some(path) = this.scan.read().path(id) else {
        return;
    };
    this.detail.read = Some(cx.spawn(async move |this, cx| {
        let modified = cx
            .background_spawn(async move {
                std::fs::symlink_metadata(&path)
                    .and_then(|metadata| metadata.modified())
                    .ok()
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            if this.detail.id == Some(id) {
                this.detail.modified = modified.map(|time| format::date(time).into());
                cx.notify();
            }
        });
    }));
}

/// What only the selection has and no row shows, as one quiet sentence: its item count and
/// modified date, or on "Not accounted for" what it holds. No size and no path: the row and the
/// breadcrumb carry those.
pub(super) fn render(this: &ScanWindow, tree: &Tree, palette: &Palette) -> Div {
    let line = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(TEXT_SM)
        .text_color(palette.muted)
        .font_features(ui::tabular());
    let selected = if this.lens_open() {
        this.lens_selected().map(Row::Entry)
    } else {
        this.selected()
    };
    match selected {
        Some(Row::Entry(id)) => {
            let Some(entry) = tree.entry(id) else {
                return line;
            };
            let items = (entry.kind() == Kind::Directory && entry.state() == State::Ok)
                .then(|| format::items(entry.items()));
            let modified = this
                .detail
                .modified
                .as_ref()
                .map(|date| format!("modified {}", date.replace(", ", " at ")));
            let sentence = match (items, modified) {
                (Some(items), Some(modified)) => format!("{items}, {modified}"),
                (Some(items), None) => items,
                (None, Some(modified)) => capitalize(&modified),
                (None, None) => String::new(),
            };
            line.child(sentence)
        }
        Some(Row::NotAccountedFor) => line.child(
            "Used space the scan can't see: local snapshots, blocked folders and cloned files",
        ),
        None => line,
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}
