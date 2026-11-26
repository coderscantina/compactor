//! Small shared elements on raw gpui, built from the tokens in [`crate::theme`].

use std::sync::{Arc, LazyLock};

use gpui::{
    Div, FontFeatures, Hsla, ParentElement, Pixels, SharedString, Styled, Svg, div, px, svg,
};

use crate::theme::{self, Palette, TEXT_BADGE, TEXT_SM};

/// A Hugeicons icon, colored like the text beside it unless told otherwise.
pub fn icon(name: &str, size: Pixels, color: impl Into<Hsla>) -> Svg {
    svg()
        .path(theme::icon_path(name))
        .size(size)
        .flex_none()
        .text_color(color)
}

static TABULAR: LazyLock<FontFeatures> =
    LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));

/// Tabular figures, for every size and count.
pub fn tabular() -> FontFeatures {
    TABULAR.clone()
}

/// A number in tabular figures that never wraps.
pub fn figure(text: impl Into<SharedString>) -> Div {
    div()
        .font_features(tabular())
        .whitespace_nowrap()
        .flex_none()
        .child(text.into())
}

/// A 13 px figure's baseline sits closer to its line box's centre than a 15 px name's: gpui
/// puts the baseline `(ascent - descent) / 2` below the centre, 0.35 em for Geist (ascent 0.92,
/// descent 0.22). This moves a row size down by the difference, so it shares the name's baseline.
const ROW_SIZE_SHIFT: Pixels = px((15. - 13.) * 0.35);

/// The size at the right of a list row (columns, lens, find, basket): 13 px regular tabular
/// figures in the quiet figure ink, on the name's baseline. The selected row's is one step
/// stronger, never bold.
pub fn row_size(text: impl Into<SharedString>, selected: bool, palette: &Palette) -> Div {
    figure(text)
        .relative()
        .top(ROW_SIZE_SHIFT)
        .text_size(TEXT_SM)
        .text_color(if selected {
            palette.text
        } else {
            palette.figure
        })
}

/// A keyboard hint such as `R` or `⌘I`.
pub fn kbd(keys: &'static str, palette: &Palette) -> Div {
    // Geist has no key symbols such as ⌘; the system font draws them.
    let family = if keys.is_ascii() {
        theme::SANS
    } else {
        ".SystemUIFont"
    };
    div()
        .font_family(family)
        .text_size(px(12.))
        .px(px(5.))
        .h(px(18.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .bg(palette.kbd)
        .text_color(palette.kbd_text)
        .child(keys)
}

/// Shrink factor of whatever must give way before a row's name does. Flex shrinks in proportion
/// to factor times size, so a factor this large leaves the name its width until the note or
/// badge is down to nothing.
pub const GIVES_WAY_FIRST: f32 = 1000.;

/// A quiet note beside a value: an optional icon and muted text. In a tight row the text gives
/// way first, down to the icon.
pub fn note(icon_name: Option<&str>, text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .flex_shrink(GIVES_WAY_FIRST)
        .min_w(if icon_name.is_some() {
            theme::ICON_SM
        } else {
            px(0.)
        })
        .overflow_hidden()
        .items_center()
        .gap(px(4.))
        .text_size(TEXT_SM)
        .text_color(color)
        .children(icon_name.map(|name| icon(name, theme::ICON_SM, color)))
        .child(div().min_w_0().truncate().child(text.into()))
}

/// A badge: 11 px muted text in a 1 px rounded box with no fill, such as a rule's tag. In a tight
/// row it shrinks before the name does: its text ends in "…", then the box is clipped away
/// completely, so no sliver of it takes room from the name.
pub fn badge(text: impl Into<SharedString>, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_shrink(GIVES_WAY_FIRST)
        .min_w_0()
        .overflow_hidden()
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .px(px(5.))
                .border_1()
                .border_color(palette.badge_border)
                .rounded(px(4.))
                .text_size(TEXT_BADGE)
                .text_color(palette.muted)
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text.into()),
        )
}
