//! The columns strip: one virtualised list per open folder, side by side, scrolling sideways so
//! the newest column stays in view.

use std::ops::Range;

use compactor_scan::Tree;
use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px, uniform_list,
};

use super::ScanWindow;
use super::filter::BAR_HEIGHT;
use super::navigation::{self, Column, Row};
use super::row::{self, Decoration, RowData};
use crate::theme::{self, COLUMN_WIDTH, Palette, ROW_HEIGHT};

pub(super) fn render(
    this: &ScanWindow,
    entity: Entity<ScanWindow>,
    palette: &Palette,
) -> Stateful<gpui::Div> {
    div()
        .id("columns")
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .overflow_x_scroll()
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
                        .w(COLUMN_WIDTH)
                        .flex_none()
                        .h_full()
                        .border_r_1()
                        .border_color(palette.hairline)
                        // Room for the filter bar over the column's bottom.
                        .when(column.filter().is_some(), |column| column.pb(BAR_HEIGHT))
                        .child(
                            uniform_list(
                                ("column", index),
                                column.len(),
                                move |range, window, cx| rows(&entity, index, range, window, cx),
                            )
                            .track_scroll(&list)
                            .py(px(4.))
                            .size_full(),
                        )
                }),
        )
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
    let tree = this.scan.read();
    range
        .map(|index| {
            let Some(data) = row_data(this, &tree, column, index, focused, cx) else {
                // The scanner replaced the entry since this frame started; it is gone next frame.
                return div().h(ROW_HEIGHT).into_any_element();
            };
            let weak = entity.downgrade();
            row::render(("row", index), data, &palette)
                .on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |this, cx| this.click(column_index, index, window, cx));
                })
                .into_any_element()
        })
        .collect()
}

fn row_data(
    this: &ScanWindow,
    tree: &Tree,
    column: &Column,
    index: usize,
    focused: bool,
    cx: &App,
) -> Option<RowData> {
    let mode = this.navigator.mode();
    // On a volume root the rows are shares of the used space, the row not accounted for included.
    let parent = tree.entry(column.dir())?.size(mode) + column.not_accounted_for().unwrap_or(0);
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
            let size = entry.size(mode);
            RowData {
                name: entry.name().to_string_lossy().into_owned().into(),
                size,
                share: share(size),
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
