//! The reclaimable lens: every match of the scan in one flat list by size, the total on top.
//! Enter shows the selected item in the columns, Space marks or unmarks it for the basket, Cmd+A
//! marks every row, Esc closes. Lens items go to the basket set to delete for good.

use std::ops::Range;
use std::time::{Duration, Instant};

use compactor_scan::{EntryId, SizeMode, Tree};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, ScrollStrategy, StatefulInteractiveElement, Styled,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder, px, relative, uniform_list,
};

use super::{LENS, MarkAllReclaimable, Overlay, key_hint, tilde};
use crate::actions::{COLUMNS, MoveDown, MoveUp, OpenFolder, ToggleMark};
use crate::format;
use crate::scan_window::ScanWindow;
use crate::theme::{self, Palette, RADIUS, ROW_HEIGHT, TEXT_SM};
use crate::ui;

/// While a scan runs, the list is sorted again at most this often, like a column.
const RESORT_INTERVAL: Duration = Duration::from_millis(500);
/// The width of the label at the start of a row.
const LABEL_WIDTH: gpui::Pixels = px(148.);

pub(super) struct Lens {
    pub(super) focus: FocusHandle,
    /// The matches, largest first, as of the last sort.
    rows: Vec<EntryId>,
    /// The sum of the rows' sizes.
    total: u64,
    selected: Option<EntryId>,
    list: UniformListScrollHandle,
    sorted: Option<(Instant, SizeMode)>,
}

impl Lens {
    pub(super) fn new(cx: &mut Context<ScanWindow>) -> Lens {
        Lens {
            focus: cx.focus_handle(),
            rows: Vec::new(),
            total: 0,
            selected: None,
            list: UniformListScrollHandle::new(),
            sorted: None,
        }
    }

    /// Reads the matches from the tree. While a scan runs they are sorted again at most twice
    /// a second, and entries removed meanwhile drop out.
    fn refresh(&mut self, tree: &Tree, mode: SizeMode, scanning: bool) {
        let due = self.sorted.is_none_or(|(at, sorted_mode)| {
            !scanning || sorted_mode != mode || at.elapsed() >= RESORT_INTERVAL
        });
        if due {
            self.rows = tree.reclaimable().collect();
            self.rows.sort_by(|a, b| {
                let (a, b) = (tree.entry(*a), tree.entry(*b));
                let size = |e: &Option<compactor_scan::Entry<'_>>| e.map_or(0, |e| e.size(mode));
                size(&b)
                    .cmp(&size(&a))
                    .then_with(|| a.map(|e| e.name()).cmp(&b.map(|e| e.name())))
            });
            self.sorted = Some((Instant::now(), mode));
        } else {
            self.rows.retain(|id| tree.entry(*id).is_some());
        }
        self.total = self
            .rows
            .iter()
            .filter_map(|id| tree.entry(*id))
            .map(|entry| entry.size(mode))
            .sum();
        if self.index().is_none() {
            self.selected = self.rows.first().copied();
        }
    }

    fn index(&self) -> Option<usize> {
        let selected = self.selected?;
        self.rows.iter().position(|id| *id == selected)
    }

    fn move_by(&mut self, delta: isize) {
        let Some(index) = self.index() else {
            return;
        };
        let last = self.rows.len().saturating_sub(1);
        let next = index.saturating_add_signed(delta).min(last);
        self.selected = Some(self.rows[next]);
        self.list.scroll_to_item(next, ScrollStrategy::Nearest);
    }
}

impl ScanWindow {
    fn lens(&mut self) -> Option<&mut Lens> {
        match &mut self.reclaimable.overlay {
            Some(Overlay::Lens(lens)) => Some(lens),
            _ => None,
        }
    }

    fn lens_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(lens) = self.lens() {
            lens.move_by(-1);
            cx.notify();
        }
    }

    fn lens_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(lens) = self.lens() {
            lens.move_by(1);
            cx.notify();
        }
    }

    /// Closes the lens and selects its item in the columns.
    fn lens_go(&mut self, _: &OpenFolder, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.lens().and_then(|lens| lens.selected) else {
            return;
        };
        self.close_lens(window, cx);
        self.navigate_to(id, cx);
    }

    /// The selected row while the lens is open.
    pub(crate) fn lens_selected(&self) -> Option<EntryId> {
        match &self.reclaimable.overlay {
            Some(Overlay::Lens(lens)) => lens.selected,
            _ => None,
        }
    }

    /// Space marks the selected row, or unmarks it when it is marked.
    fn lens_mark(&mut self, _: &ToggleMark, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(marker), Some(id)) = (self.reclaimable.marker.clone(), self.lens_selected())
        else {
            return;
        };
        let tree = self.scan().read();
        if let Some(path) = tree.path(id) {
            if marker.is_marked(&path, cx) {
                marker.unmark(&path, cx);
            } else {
                marker.mark(&tree, id, cx);
            }
        }
        drop(tree);
        cx.notify();
    }

    /// Cmd+A marks every row that isn't marked yet.
    fn lens_mark_all(&mut self, _: &MarkAllReclaimable, _: &mut Window, cx: &mut Context<Self>) {
        let Some(marker) = self.reclaimable.marker.clone() else {
            return;
        };
        let rows = self
            .lens()
            .map(|lens| lens.rows.clone())
            .unwrap_or_default();
        let tree = self.scan().read();
        for id in rows {
            if let Some(path) = tree.path(id)
                && !marker.is_marked(&path, cx)
            {
                marker.mark(&tree, id, cx);
            }
        }
        drop(tree);
        cx.notify();
    }

    fn lens_click(&mut self, id: EntryId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(lens) = self.lens() {
            lens.selected = Some(id);
            let focus = lens.focus.clone();
            window.focus(&focus, cx);
            cx.notify();
        }
    }
}

pub(super) fn render(
    this: &mut ScanWindow,
    palette: &Palette,
    cx: &mut Context<ScanWindow>,
) -> AnyElement {
    let (scanning, mode) = (this.is_scanning(), this.size_mode());
    let mut overlay = this.reclaimable.overlay.take();
    let Some(Overlay::Lens(lens)) = &mut overlay else {
        this.reclaimable.overlay = overlay;
        return div().into_any_element();
    };
    lens.refresh(&this.scan().read(), mode, scanning);
    let (count, total, focus, list) = (
        lens.rows.len(),
        lens.total,
        lens.focus.clone(),
        lens.list.clone(),
    );
    this.reclaimable.overlay = overlay;
    let can_mark = this.reclaimable.marker.is_some();
    let entity = cx.entity();

    let folders = match count {
        1 => "1 folder".to_string(),
        n => format!("{} folders", format::count(n as u64)),
    };
    let header = div()
        .flex_none()
        .flex()
        .flex_col()
        .px(px(16.))
        .border_b_1()
        .border_color(palette.hairline)
        .child(
            div()
                .h(px(40.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.strong)
                        .child("Reclaimable"),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(TEXT_SM)
                        .text_color(palette.muted)
                        .child(if scanning {
                            format!("{folders} so far")
                        } else {
                            folders
                        }),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_baseline()
                        .gap(px(5.))
                        .child(
                            ui::figure(format::size(total))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.strong),
                        )
                        .child(div().text_size(TEXT_SM).text_color(palette.muted).child(
                            match mode {
                                SizeMode::Disk => "on disk",
                                SizeMode::Logical => "logical",
                            },
                        )),
                ),
        )
        .child(
            // Hints that don't fit wrap onto a hidden second line, so whole hints drop.
            div()
                .h(px(28.))
                .overflow_hidden()
                .flex()
                .flex_wrap()
                .gap_x(px(16.))
                .text_size(TEXT_SM)
                .text_color(palette.muted)
                .children(
                    [
                        key_hint("↵", "Show in columns", true, palette),
                        key_hint("Space", "Mark", can_mark, palette),
                        key_hint("⌘A", "Mark all", can_mark, palette),
                        key_hint("esc", "Close", true, palette),
                    ]
                    .map(|hint| hint.h(px(24.))),
                ),
        );

    let body = if count == 0 {
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .text_color(palette.muted)
            .child(if scanning {
                "No reclaimable folders found so far"
            } else {
                "No reclaimable folders in this scan"
            })
            .into_any_element()
    } else {
        uniform_list("lens", count, move |range, window, cx| {
            rows(&entity, range, window, cx)
        })
        .track_scroll(&list)
        .py(px(4.))
        .flex_1()
        .into_any_element()
    };

    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .key_context(COLUMNS)
        .child(
            div()
                .size_full()
                .flex()
                .flex_col()
                .key_context(LENS)
                .track_focus(&focus)
                .on_action(cx.listener(ScanWindow::lens_up))
                .on_action(cx.listener(ScanWindow::lens_down))
                .on_action(cx.listener(ScanWindow::lens_go))
                .on_action(cx.listener(ScanWindow::lens_mark))
                .on_action(cx.listener(ScanWindow::lens_mark_all))
                .child(header)
                .child(body),
        )
        .into_any_element()
}

/// The visible rows, read from the tree for this frame.
fn rows(
    entity: &Entity<ScanWindow>,
    range: Range<usize>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let this = entity.read(cx);
    let Some(Overlay::Lens(lens)) = &this.reclaimable.overlay else {
        return Vec::new();
    };
    let palette = theme::palette(cx);
    let mode = this.size_mode();
    let focused = lens.focus.is_focused(window);
    let marker = this.reclaimable.marker.as_deref();
    let tree = this.scan().read();
    range
        .map(|index| {
            let id = lens.rows[index];
            let (Some(entry), Some(path)) = (tree.entry(id), tree.path(id)) else {
                // Removed since the last sort; gone next frame.
                return div().h(ROW_HEIGHT).into_any_element();
            };
            let parent = path.parent().map_or_else(String::new, tilde);
            let size = entry.size(mode);
            let row = Row {
                label: entry.rule_label().unwrap_or_default().to_owned(),
                name: entry.name().to_string_lossy().into_owned(),
                parent,
                size,
                share: if lens.total == 0 {
                    0.
                } else {
                    (size as f64 / lens.total as f64) as f32
                },
                selected: lens.selected == Some(id),
                focused,
                marked: marker.is_some_and(|marker| marker.is_marked(&path, cx)),
            };
            let weak = entity.downgrade();
            row.render(index, &palette)
                .on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| this.lens_click(id, window, cx));
                })
                .into_any_element()
        })
        .collect()
}

struct Row {
    label: String,
    name: String,
    parent: String,
    size: u64,
    /// The share of the lens total, 0 to 1.
    share: f32,
    selected: bool,
    focused: bool,
    marked: bool,
}

impl Row {
    /// Mark gutter, label, name, parent path and size, with the share bar under them. In a tight
    /// row the path gives way first, then the name.
    fn render(self, index: usize, palette: &Palette) -> gpui::Stateful<Div> {
        let muted: Hsla = palette.muted.into();
        let background = match (self.selected, self.focused) {
            (true, true) => Some(palette.selection),
            (true, false) => Some(palette.selection_quiet),
            _ => None,
        };
        div()
            .id(("lens-row", index))
            .h(ROW_HEIGHT)
            .px(px(4.))
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(3.))
                    .pl(px(4.))
                    .pr(px(8.))
                    .rounded(RADIUS)
                    .when_some(background, |row, color| row.bg(color))
                    .when(background.is_none(), |row| {
                        row.hover(|style| style.bg(palette.hover))
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().w(px(8.)).flex_none().flex().justify_center().when(
                                self.marked,
                                |gutter| {
                                    gutter.child(
                                        div().size(px(6.)).rounded_full().bg(palette.accent.fill),
                                    )
                                },
                            ))
                            .child(
                                div()
                                    .w(LABEL_WIDTH)
                                    .flex_none()
                                    .truncate()
                                    .text_size(TEXT_SM)
                                    .text_color(muted)
                                    .child(self.label),
                            )
                            .child(
                                div()
                                    .min_w(px(64.))
                                    .truncate()
                                    .text_color(if self.selected && self.focused {
                                        palette.strong
                                    } else {
                                        palette.text
                                    })
                                    .child(self.name),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex_shrink(4.)
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis_start()
                                    .text_size(TEXT_SM)
                                    .text_color(muted)
                                    .child(self.parent),
                            )
                            .child(
                                ui::figure(format::size(self.size))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.strong),
                            ),
                    )
                    .child(
                        div().h(px(3.)).ml(px(16.)).child(
                            div()
                                .h_full()
                                .rounded(px(1.5))
                                .when(self.share >= 0.01, |fill| {
                                    fill.w(relative(self.share.min(1.))).bg(palette.accent.bar)
                                }),
                        ),
                    ),
            )
    }
}
