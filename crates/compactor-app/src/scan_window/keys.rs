//! The keys card (`?`): every key of the key map in two columns, read from [`KEY_MAP`], floating
//! over the window. `?`, Esc or a click anywhere closes it.

use std::sync::LazyLock;

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Pixels, StatefulInteractiveElement, Styled, Window, div, px,
};

use super::ScanWindow;
use super::overlay;
use crate::actions::{KEY_MAP, ShowKeys};
use crate::theme::{self, Palette, ROW_HEIGHT, TEXT_SM, TITLE_BAR_HEIGHT};
use crate::ui;

/// The card's width when the window has room for it.
const WIDTH: Pixels = px(720.);
/// The key column of each half, so the labels line up.
const KEYS_WIDTH: Pixels = px(56.);

/// One line per action with a key, its first key as glyphs, in key map order. An action bound in
/// several places, such as Quick Look or moving in the basket, is listed once.
static LINES: LazyLock<Vec<(String, &'static str)>> = LazyLock::new(|| {
    let mut seen = Vec::new();
    let mut lines = Vec::new();
    for binding in KEY_MAP {
        let Some(keys) = binding.keys.first() else {
            continue;
        };
        let name = (binding.action)().name();
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        lines.push((overlay::glyphs(keys), binding.label));
    }
    lines
});

impl ScanWindow {
    pub(super) fn show_keys(&mut self, _: &ShowKeys, _: &mut Window, cx: &mut Context<Self>) {
        self.keys_open = !self.keys_open;
        cx.notify();
    }

    /// Closes the card. `false` when it wasn't open.
    pub(super) fn close_keys(&mut self, cx: &mut Context<Self>) -> bool {
        let open = std::mem::take(&mut self.keys_open);
        if open {
            cx.notify();
        }
        open
    }
}

pub(super) fn render(
    this: &ScanWindow,
    window: &Window,
    cx: &mut Context<ScanWindow>,
) -> Option<AnyElement> {
    if !this.keys_open {
        return None;
    }
    let palette = theme::palette(cx);
    let viewport = window.viewport_size();
    let (first, second) = LINES.split_at(LINES.len().div_ceil(2));
    let half = |lines: &'static [(String, &'static str)]| {
        div().flex_1().min_w_0().flex().flex_col().children(
            lines
                .iter()
                .map(|(keys, label)| line(keys, label, &palette)),
        )
    };
    let card = div()
        .id("keys")
        .w(WIDTH.min(viewport.width - px(32.)))
        .max_h(viewport.height - TITLE_BAR_HEIGHT - px(16.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .bg(palette.float)
        .border_1()
        .border_color(palette.hairline)
        .rounded(theme::RADIUS)
        .shadow_lg()
        .px(px(16.))
        .pt(px(8.))
        .pb(px(10.))
        .child(
            div()
                .h(ROW_HEIGHT)
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.strong)
                .child("Keys")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(TEXT_SM)
                        .font_weight(FontWeight::NORMAL)
                        .text_color(palette.muted)
                        .child(chip("?", &palette))
                        .child("or")
                        .child(chip("Esc", &palette))
                        .child("closes"),
                ),
        )
        .child(
            div()
                .mt(px(4.))
                .flex()
                .gap(px(24.))
                .child(half(first))
                .child(half(second)),
        );
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(TITLE_BAR_HEIGHT + px(8.))
            .px(px(16.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_keys(cx);
                }),
            )
            .child(card)
            .into_any_element(),
    )
}

fn line(keys: &'static str, label: &'static str, palette: &Palette) -> impl IntoElement {
    div()
        .h(ROW_HEIGHT)
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .w(KEYS_WIDTH)
                .flex_none()
                .flex()
                .justify_end()
                .child(chip(keys, palette)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(palette.text)
                .child(label),
        )
}

/// A key as `ui::kbd` draws it, on the selection gray so it shows on the card's float surface.
fn chip(keys: &'static str, palette: &Palette) -> gpui::Div {
    ui::kbd(keys, palette).bg(palette.selection)
}
