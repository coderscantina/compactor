//! The one-line path bar: the selection's path, size, item count and modified date, of the lens's
//! row while the lens is open. The date is read on demand for the selection only, off the main
//! thread.

use compactor_scan::{EntryId, Kind, SizeMode, State, Tree};
use gpui::{
    AppContext, Context, Div, FontWeight, ParentElement, SharedString, Styled, Task, div,
    prelude::FluentBuilder, px,
};

use super::{Row, ScanWindow};
use crate::format;
use crate::theme::{PATH_BAR_HEIGHT, Palette, TEXT_SM};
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

pub(super) fn render(this: &ScanWindow, tree: &Tree, palette: &Palette) -> Div {
    let mode = this.size_mode();
    let mode_label = match mode {
        SizeMode::Disk => "on disk",
        SizeMode::Logical => "logical",
    };
    let bar = div()
        .h(PATH_BAR_HEIGHT)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(16.))
        .text_size(TEXT_SM);
    let selected = if this.lens_open() {
        this.lens_selected().map(Row::Entry)
    } else {
        this.selected()
    };
    match selected {
        Some(Row::Entry(id)) => {
            let Some(entry) = tree.entry(id) else {
                return bar;
            };
            let path = tree
                .path(id)
                .map_or_else(String::new, |path| path.display().to_string());
            let sized = matches!(entry.state(), State::Ok | State::Linked);
            let items = (entry.kind() == Kind::Directory && entry.state() == State::Ok)
                .then(|| format::items(entry.items()));
            bar.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis_start()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(palette.text)
                    .child(path),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_baseline()
                    .gap(px(14.))
                    .text_color(palette.muted)
                    .when(sized, |line| {
                        line.child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(5.))
                                .child(
                                    ui::figure(format::size(entry.size(mode)))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(palette.strong),
                                )
                                .child(mode_label),
                        )
                    })
                    .children(items.map(ui::figure))
                    .children(
                        this.detail
                            .modified
                            .clone()
                            .map(|date| ui::figure(format!("Modified {date}"))),
                    ),
            )
        }
        Some(Row::NotAccountedFor) => {
            let size = this
                .navigator
                .active_column()
                .not_accounted_for()
                .unwrap_or(0);
            bar.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.text)
                    .child(
                        "Used space the scan can't see: local snapshots, blocked folders and cloned files",
                    ),
            )
            .child(
                ui::figure(format::size(size))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.strong),
            )
        }
        None => bar,
    }
}
