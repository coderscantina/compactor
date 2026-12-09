//! The columns strip: one virtualised list per open folder, side by side, scrolling sideways so
//! the newest column stays in view.
//!
//! Each column position keeps its own width (see `widths`). A handle over each column's right
//! hairline resizes it: drag it, or double-click it to fit the longest name. The handles lie over
//! the whole columns area, so they win over the rows on both sides and over the basket's edge.
//!
//! A scroll gesture moves the strip sideways or a column up and down, never both: the strip and
//! every list lock a trackpad gesture to its dominant axis (gpui's `restrict_scroll_to_axis`).

use std::ops::Range;

use compactor_scan::Tree;
use gpui::{
    AnyElement, App, Context, CursorStyle, DispatchPhase, Entity, InteractiveElement, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, SharedString, Stateful,
    StatefulInteractiveElement, Styled, TextRun, UniformList, Window, canvas, div, font,
    prelude::FluentBuilder, px, uniform_list,
};

use super::ScanWindow;
use super::filter::BAR_HEIGHT;
use super::navigation::{self, Column, Row};
use super::row::{self, Decoration, RowData};
use super::widths;
use crate::actions::{NarrowColumn, ResetColumnWidths, WidenColumn};
use crate::theme::{self, BASKET_WIDTH, COLUMN_STEP, Palette, ROW_HEIGHT, TEXT_BASE};

/// The handle's hit area, centred on the hairline.
const HANDLE_WIDTH: Pixels = px(8.);
/// Fitting measures this many of the longest names by character count, so a column of a
/// hundred thousand entries fits as fast as a short one.
const FIT_CANDIDATES: usize = 64;

/// A divider being dragged.
pub(super) struct ColumnDrag {
    position: usize,
    start_x: Pixels,
    start_width: Pixels,
    /// The strip's content width when the drag started. While it lasts the strip keeps at least
    /// this width, so narrowing a column never scrolls the columns under the pointer.
    start_total: Pixels,
}

pub(super) fn render(
    this: &ScanWindow,
    entity: Entity<ScanWindow>,
    palette: &Palette,
) -> Stateful<gpui::Div> {
    let count = this.navigator.columns().len();
    let slack = this.drag.as_ref().map_or(px(0.), |drag| {
        (drag.start_total - this.widths.left(count)).max(px(0.))
    });
    div()
        .id("columns")
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .pr(slack)
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .track_scroll(&this.columns_scroll)
        .children(
            this.navigator
                .columns()
                .iter()
                .enumerate()
                .map(|(index, column)| {
                    let entity = entity.clone();
                    let list = this.lists[index].1.clone();
                    div()
                        .w(this.widths.get(index))
                        .flex_none()
                        .h_full()
                        .border_r_1()
                        .border_color(palette.hairline)
                        .relative()
                        // Room for the filter bar over the column's bottom.
                        .when(column.filter().is_some(), |column| column.pb(BAR_HEIGHT))
                        .children(empty_note(this, column, palette))
                        .child(
                            axis_locked(
                                uniform_list(
                                    ("column", index),
                                    column.len(),
                                    move |range, window, cx| {
                                        rows(&entity, index, range, window, cx)
                                    },
                                )
                                .track_scroll(&list),
                            )
                            .py(px(4.))
                            .size_full(),
                        )
                }),
        )
}

/// What a column without rows says: a filter that matches nothing and how to drop it, or that
/// the folder is empty. Nothing while the first scan may still fill it.
fn empty_note(this: &ScanWindow, column: &Column, palette: &Palette) -> Option<gpui::Div> {
    if !column.is_empty() {
        return None;
    }
    let lines: &[&str] = if column.filter().is_some() {
        &["No names match", "Esc clears the filter"]
    } else if this.full_scan.is_none() {
        &["Empty folder"]
    } else {
        return None;
    };
    Some(
        div()
            .absolute()
            .top(px(4.))
            .left_0()
            .right_0()
            .px(px(16.))
            .text_size(theme::TEXT_SM)
            .text_color(palette.muted)
            .children(lines.iter().map(|line| {
                div()
                    .h(ROW_HEIGHT)
                    .flex()
                    .items_center()
                    .truncate()
                    .child(*line)
            })),
    )
}

/// The list scrolls only along its own axis, so a sideways swipe doesn't move it up or down.
/// `UniformList` has no `restrict_scroll_to_axis` of its own, so this sets the style directly.
fn axis_locked(mut list: UniformList) -> UniformList {
    list.style().restrict_scroll_to_axis = Some(true);
    list
}

/// The resize handles, one per column, placed over the columns area at each column's right
/// hairline as the strip is scrolled. Handles scrolled out of the strip are left out.
pub(super) fn handles(
    this: &ScanWindow,
    window: &Window,
    entity: &Entity<ScanWindow>,
    palette: &Palette,
) -> Vec<AnyElement> {
    let scrolled = this.columns_scroll.offset().x;
    let strip = window.viewport_size().width - BASKET_WIDTH;
    let dragging = this.drag.as_ref().map(|drag| drag.position);
    (0..this.navigator.columns().len())
        .filter_map(|position| {
            // The hairline is the column's last pixel.
            let edge = this.widths.left(position + 1) + scrolled;
            if edge < px(1.) || edge > strip + px(1.) {
                return None;
            }
            let entity = entity.clone();
            let active = dragging == Some(position);
            let line = div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(HANDLE_WIDTH / 2. - px(1.))
                .w(px(2.))
                .when(active, |line| line.bg(palette.muted))
                .when(!active, |line| {
                    line.group_hover("column-handle", |style| style.bg(palette.muted))
                });
            Some(
                div()
                    .id(("column-handle", position))
                    .group("column-handle")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(edge - HANDLE_WIDTH / 2.)
                    .w(HANDLE_WIDTH)
                    .cursor(CursorStyle::ResizeColumn)
                    .block_mouse_except_scroll()
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        cx.stop_propagation();
                        let (x, clicks) = (event.position.x, event.click_count);
                        entity.update(cx, |this, cx| {
                            if clicks >= 2 {
                                this.fit_column(position, window, cx);
                            } else {
                                this.start_drag(position, x, cx);
                            }
                        });
                    })
                    .child(line)
                    .into_any_element(),
            )
        })
        .collect()
}

/// While a divider is dragged: a layer over the window that keeps the resize cursor and the
/// rows' hover off, and follows the pointer, also outside the window, until the button comes up.
pub(super) fn drag_layer(this: &ScanWindow, cx: &mut Context<ScanWindow>) -> Option<AnyElement> {
    this.drag.as_ref()?;
    let entity = cx.entity();
    Some(
        div()
            .id("column-drag")
            .absolute()
            .inset_0()
            .cursor(CursorStyle::ResizeColumn)
            .occlude()
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moved = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                moved.update(cx, |this, cx| {
                                    if event.pressed_button == Some(MouseButton::Left) {
                                        this.drag_to(event.position.x, cx);
                                    } else {
                                        // The button came up where the window didn't see it.
                                        this.end_drag(cx);
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                                entity.update(cx, |this, cx| this.end_drag(cx));
                            }
                        });
                    },
                )
                .size_full(),
            )
            .into_any_element(),
    )
}

impl ScanWindow {
    /// The width of the column at `position`.
    pub(super) fn column_width(&self, position: usize) -> Pixels {
        self.widths.get(position)
    }

    /// Where the column at `position` starts in the strip, before scrolling.
    pub(super) fn column_left(&self, position: usize) -> Pixels {
        self.widths.left(position)
    }

    /// The column widths of the open columns, for the control channel.
    pub(super) fn describe_widths(&self) -> String {
        (0..self.navigator.columns().len())
            .map(|position| f32::from(self.widths.get(position)).to_string())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The strip's horizontal offset and each list's vertical one, in pixels scrolled, for the
    /// control channel.
    pub(super) fn describe_scroll(&self) -> String {
        let lists = (0..self.navigator.columns().len())
            .map(|position| {
                f32::from(-self.lists[position].1.0.borrow().base_handle.offset().y).to_string()
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{}/{lists}", f32::from(-self.columns_scroll.offset().x))
    }

    fn start_drag(&mut self, position: usize, x: Pixels, cx: &mut Context<Self>) {
        self.drag = Some(ColumnDrag {
            position,
            start_x: x,
            start_width: self.widths.get(position),
            start_total: self.widths.left(self.navigator.columns().len()),
        });
        cx.notify();
    }

    fn drag_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        let (position, width) = (drag.position, drag.start_width + (x - drag.start_x));
        if self.widths.get(position) != widths::clamp(width) {
            self.widths.set(position, width);
            cx.notify();
        }
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        if self.widths.get(drag.position) != drag.start_width {
            self.width_set(drag.position, cx);
        }
        cx.notify();
    }

    /// After the user set a column's width: saves it as the default for that position in new
    /// windows, and lets the strip bring the newest column back into view.
    fn width_set(&mut self, position: usize, cx: &mut Context<Self>) {
        let width = self.widths.get(position);
        crate::prefs::update(cx, |prefs| {
            widths::save(&mut prefs.column_widths, position, width);
        });
        self.strip = None;
        cx.notify();
    }

    /// Fits a column to its longest name and the size cell, within the limits.
    fn fit_column(&mut self, position: usize, window: &Window, cx: &mut Context<Self>) {
        let Some(column) = self.navigator.columns().get(position) else {
            return;
        };
        let mut names: Vec<String> = {
            let tree = self.scan.read();
            (0..column.len())
                .filter_map(|index| match column.row(index)? {
                    Row::Entry(id) => Some(tree.entry(id)?.name().to_string_lossy().into_owned()),
                    Row::NotAccountedFor => Some(navigation::NOT_ACCOUNTED_FOR.to_owned()),
                })
                .collect()
        };
        names.sort_unstable_by_key(|name| std::cmp::Reverse(name.chars().count()));
        names.truncate(FIT_CANDIDATES);
        let longest = names
            .into_iter()
            .map(|name| name_width(name.into(), window))
            .fold(px(0.), Pixels::max);
        self.widths.set(position, widths::fit(longest, row::CHROME));
        self.width_set(position, cx);
    }

    fn step_column(&mut self, delta: Pixels, cx: &mut Context<Self>) {
        let position = self.navigator.active();
        let width = self.widths.get(position) + delta;
        self.widths.set(position, width);
        self.width_set(position, cx);
    }

    pub(super) fn widen_column(&mut self, _: &WidenColumn, _: &mut Window, cx: &mut Context<Self>) {
        self.step_column(COLUMN_STEP, cx);
    }

    pub(super) fn narrow_column(
        &mut self,
        _: &NarrowColumn,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_column(-COLUMN_STEP, cx);
    }

    /// Every column back to the default width, here and for new windows.
    pub(super) fn reset_column_widths(
        &mut self,
        _: &ResetColumnWidths,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.widths.reset();
        crate::prefs::update(cx, |prefs| prefs.column_widths.clear());
        self.strip = None;
        cx.notify();
    }
}

/// The width of a row's name as it is drawn.
fn name_width(name: SharedString, window: &Window) -> Pixels {
    let run = TextRun {
        len: name.len(),
        font: font(theme::SANS),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(name, TEXT_BASE, &[run], None)
        .width
}

/// The visible rows of one column, read from the tree for this frame.
fn rows(
    entity: &Entity<ScanWindow>,
    column_index: usize,
    range: Range<usize>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let this = entity.read(cx);
    let Some(column) = this.navigator.columns().get(column_index) else {
        return Vec::new();
    };
    let palette = theme::palette(cx);
    let focused = this.navigator.active() == column_index && this.focus.is_focused(window);
    let mode = this.navigator.mode();
    let tree = this.scan.read();
    // On a volume root the rows are shares of the used space, the row not accounted for included.
    let Some(parent) = tree.entry(column.dir()).map(|entry| {
        entry.size(mode)
            + this.held_size(&tree, column.dir(), mode)
            + column.not_accounted_for().unwrap_or(0)
    }) else {
        return range
            .map(|_| div().h(ROW_HEIGHT).into_any_element())
            .collect();
    };
    range
        .map(|index| {
            let Some(mut data) = row_data(this, &tree, column, index, mode, parent, focused, cx)
            else {
                // The scanner replaced the entry since this frame started; it is gone next frame.
                return div().h(ROW_HEIGHT).into_any_element();
            };
            // A badge with no room for a few letters would leave only a sliver of its box.
            if !data.decoration.tags.is_empty() {
                let room = this.widths.get(column_index)
                    - row::CHROME
                    - name_width(data.name.clone(), window);
                if room < row::BADGE_ROOM {
                    data.decoration.tags.clear();
                }
            }
            let weak = entity.downgrade();
            row::render(("row", index), data, &palette)
                .on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| this.click(column_index, index, window, cx));
                })
                .into_any_element()
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn row_data(
    this: &ScanWindow,
    tree: &Tree,
    column: &Column,
    index: usize,
    mode: compactor_scan::SizeMode,
    parent: u64,
    focused: bool,
    cx: &App,
) -> Option<RowData> {
    let share = |size: u64| {
        if parent == 0 {
            0.0
        } else {
            (size as f64 / parent as f64) as f32
        }
    };
    let row = column.row(index)?;
    let selected = column.selected() == Some(row);
    Some(match row {
        Row::Entry(id) => {
            let entry = tree.entry(id)?;
            let mut decoration = Decoration::default();
            for decorator in &this.decorators {
                decorator(entry, &mut decoration, cx);
            }
            let size = entry.size(mode) + this.held_size(tree, id, mode);
            RowData {
                name: entry.name().to_string_lossy().into_owned().into(),
                size,
                share: share(size),
                pending: size == 0 && this.is_pending(tree, entry),
                state: entry.state(),
                opens: navigation::opens(tree, id),
                busy: this.is_busy(id),
                selected,
                focused,
                synthetic: false,
                decoration,
            }
        }
        Row::NotAccountedFor => {
            let size = column.not_accounted_for().unwrap_or(0);
            RowData {
                name: "Not accounted for".into(),
                size,
                share: share(size),
                pending: false,
                state: compactor_scan::State::Ok,
                opens: false,
                busy: false,
                selected,
                focused,
                synthetic: true,
                decoration: Decoration::default(),
            }
        }
    })
}
