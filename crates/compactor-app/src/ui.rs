//! Small shared elements on raw gpui, built from the tokens in [`crate::theme`].

use std::sync::{Arc, LazyLock};

use gpui::{
    Div, FontFeatures, Hsla, ParentElement, Pixels, SharedString, Styled, Svg, div, px, svg,
};

use crate::theme::{self, Palette, TEXT_SM};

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

/// A quiet note beside a value: an optional icon and muted text. In a tight row the text gives
/// way first, down to the icon.
pub fn note(icon_name: Option<&str>, text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .flex()
        .flex_shrink(4.)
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
