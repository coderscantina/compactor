//! The read-only list of the rules the scan uses: label, match and sibling of every built-in and
//! user rule. Esc closes it.

use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, div, point, prelude::FluentBuilder,
    px, relative,
};

use super::{LENS, Overlay, key_hint, rules_file, tilde};
use crate::actions::{COLUMNS, MoveDown, MoveUp};
use crate::scan_window::ScanWindow;
use crate::theme::{Palette, ROW_HEIGHT, TEXT_SM};

/// Column widths as shares of the table, the sibling takes the rest.
const LABEL_WIDTH: f32 = 0.34;
const MATCH_WIDTH: f32 = 0.38;

pub(super) struct RulesView {
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
}

impl RulesView {
    pub(super) fn new(cx: &mut Context<ScanWindow>) -> RulesView {
        RulesView {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
        }
    }
}

impl ScanWindow {
    /// Scrolls the rules view by one row.
    fn rules_scroll(&mut self, rows: f32, cx: &mut Context<Self>) {
        if let Some(Overlay::Rules(view)) = &self.reclaimable.overlay {
            let offset = view.scroll.offset();
            let max = view.scroll.max_offset().y;
            let y = (offset.y - ROW_HEIGHT * rows).min(px(0.)).max(-max);
            view.scroll.set_offset(point(offset.x, y));
            cx.notify();
        }
    }

    fn rules_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        self.rules_scroll(-1., cx);
    }

    fn rules_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        self.rules_scroll(1., cx);
    }
}

pub(super) fn render(
    this: &mut ScanWindow,
    palette: &Palette,
    cx: &mut Context<ScanWindow>,
) -> AnyElement {
    let Some(Overlay::Rules(view)) = &this.reclaimable.overlay else {
        return div().into_any_element();
    };
    let rules = this.reclaimable.rules();
    let user = rules.rules().iter().filter(|rule| !rule.built_in).count();
    let off = rules.rules().iter().filter(|rule| !rule.enabled).count();
    let mut summary = format!("{} built in", rules.rules().len() - user);
    if off > 0 {
        summary.push_str(&format!(", {off} off"));
    }
    if user > 0 {
        summary.push_str(&format!(", {user} yours"));
    }
    let cell = |width: Option<gpui::DefiniteLength>| {
        let cell = div().min_w_0().truncate();
        match width {
            Some(width) => cell.w(width).flex_none(),
            None => cell.flex_1(),
        }
    };
    let (label_w, match_w) = (Some(relative(LABEL_WIDTH)), Some(relative(MATCH_WIDTH)));
    let heading = |text: &'static str, width| {
        cell(width)
            .text_size(TEXT_SM)
            .text_color(palette.muted)
            .child(text)
    };

    let header = div()
        .flex_none()
        .px(px(16.))
        .h(px(40.))
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.strong)
                .child("Rules"),
        )
        .child(
            div()
                .flex_none()
                .text_size(TEXT_SM)
                .text_color(palette.muted)
                .child(summary),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis_start()
                .text_size(TEXT_SM)
                .text_color(palette.muted)
                .child(tilde(&rules_file())),
        )
        .child(
            div()
                .text_size(TEXT_SM)
                .text_color(palette.muted)
                .child(key_hint("esc", "Close", true, palette)),
        );

    let table_head = div()
        .flex_none()
        .mx(px(16.))
        .h(px(28.))
        .flex()
        .items_center()
        .gap(px(12.))
        .border_b_1()
        .border_color(palette.hairline)
        .child(heading("Label", label_w))
        .child(heading("Match", match_w))
        .child(heading("Sibling", None));

    let rows = rules.rules().iter().map(|rule| {
        let ink = if rule.enabled {
            palette.text
        } else {
            palette.faint
        };
        let note = match (rule.enabled, rule.built_in) {
            (false, _) => Some("Off"),
            (true, false) => Some("Yours"),
            (true, true) => None,
        };
        let pattern = if rule.cache_tag {
            format!("Holds {}", rule.pattern)
        } else {
            rule.pattern.clone()
        };
        div()
            .mx(px(16.))
            .h(ROW_HEIGHT)
            .flex_none()
            .flex()
            .items_center()
            .gap(px(12.))
            .border_b_1()
            .border_color(palette.hairline)
            .child(
                cell(label_w)
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(ink)
                            .child(rule.label.clone()),
                    )
                    .when_some(note, |cell, note| {
                        cell.child(
                            div()
                                .flex_none()
                                .text_size(TEXT_SM)
                                .text_color(palette.muted)
                                .child(note),
                        )
                    }),
            )
            .child(cell(match_w).text_color(ink).child(pattern))
            .child(match &rule.sibling {
                Some(sibling) => cell(None).text_color(ink).child(sibling.clone()),
                None => cell(None).text_color(palette.faint).child("–"),
            })
    });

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
                .track_focus(&view.focus)
                .on_action(cx.listener(ScanWindow::rules_up))
                .on_action(cx.listener(ScanWindow::rules_down))
                .child(header)
                .child(table_head)
                .child(
                    div()
                        .id("rules")
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&view.scroll)
                        .pb(px(8.))
                        .children(rows),
                ),
        )
        .into_any_element()
}
