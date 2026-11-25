//! The column filter (/): a field at the bottom of the focused column that narrows its rows to
//! names containing the text, ignoring case, as it is typed. Enter keeps the filter and gives
//! the keyboard back to the rows, Esc clears it. The narrowing itself is
//! [`Navigator::set_filter`](super::Navigator::set_filter); sizes and bars stay shares of the
//! whole folder.
//!
//! The field is drawn over the columns, outside their key context, so letters type into it.

use compactor_scan::EntryId;
use gpui::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Subscription,
    Window, div, px,
};

use super::ScanWindow;
use super::overlay;
use crate::actions::FilterColumn;
use crate::text_field::{TextField, TextFieldEvent};
use crate::theme::{Palette as Colors, ROW_HEIGHT};
use crate::ui;

/// The bar at the bottom of a filtered column.
pub(super) const BAR_HEIGHT: gpui::Pixels = ROW_HEIGHT;
/// The field in the bar, which leaves room for its focus ring.
const FIELD_HEIGHT: gpui::Pixels = px(24.);

pub(super) struct FilterField {
    input: Entity<TextField>,
    /// The folder of the column it filters.
    dir: EntryId,
    _field: Subscription,
}

impl ScanWindow {
    pub(super) fn filter_column(
        &mut self,
        _: &FilterColumn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let column = self.navigator.active_column();
        let dir = column.dir();
        let input = match &self.filter {
            Some(field) if field.dir == dir => field.input.clone(),
            _ => {
                let value = column.filter().unwrap_or_default().to_string();
                let input = cx.new(|cx| {
                    TextField::new("Filter", window, cx)
                        .with_value(&value)
                        .bordered()
                        .height(FIELD_HEIGHT)
                });
                let field = overlay::watch(&input, window, cx);
                self.filter = Some(FilterField {
                    input: input.clone(),
                    dir,
                    _field: field,
                });
                input
            }
        };
        input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Handles the filter field's events. `false` when `input` is another field.
    pub(super) fn filter_field_event(
        &mut self,
        input: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(field) = &self.filter else {
            return false;
        };
        if field.input != *input {
            return false;
        }
        let text = overlay::text(input, cx);
        match event {
            TextFieldEvent::Change if self.navigator.active_column().dir() == field.dir => {
                self.navigator.set_filter(&self.scan.read(), Some(&text));
                self.after_move(cx);
            }
            TextFieldEvent::Submit => {
                if text.is_empty() {
                    self.filter = None;
                }
                window.focus(&self.focus, cx);
                cx.notify();
            }
            TextFieldEvent::Blur if text.is_empty() => {
                self.filter = None;
                cx.notify();
            }
            _ => {}
        }
        true
    }

    /// Clears the focused column's filter. `false` when it has none and no field is open.
    pub(super) fn clear_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let dir = self.navigator.active_column().dir();
        let field = self.filter.as_ref().is_some_and(|field| field.dir == dir);
        if !field && self.navigator.active_column().filter().is_none() {
            return false;
        }
        if field {
            self.filter = None;
        }
        self.navigator.set_filter(&self.scan.read(), None);
        window.focus(&self.focus, cx);
        self.after_move(cx);
        true
    }
}

/// The filter bars of the filtered columns, placed over the bottom of each.
pub(super) fn render(this: &ScanWindow, colors: &Colors) -> Vec<AnyElement> {
    let scrolled = this.columns_scroll.offset().x;
    this.navigator
        .columns()
        .iter()
        .enumerate()
        .filter_map(|(index, column)| {
            let live = this
                .filter
                .as_ref()
                .filter(|field| field.dir == column.dir());
            let text = column.filter();
            if live.is_none() && text.is_none() {
                return None;
            }
            let content = match live {
                Some(field) => div()
                    .flex_1()
                    .min_w_0()
                    .child(field.input.clone())
                    .into_any_element(),
                None => div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.text)
                    .child(text.unwrap_or_default().to_string())
                    .into_any_element(),
            };
            Some(
                div()
                    .absolute()
                    .bottom_0()
                    .left(this.column_left(index) + scrolled)
                    .w(this.column_width(index) - px(1.))
                    .h(BAR_HEIGHT)
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .bg(colors.raised)
                    .border_t_1()
                    .border_color(colors.hairline)
                    .child(ui::kbd("/", colors))
                    .child(content)
                    .into_any_element(),
            )
        })
        .collect()
}
