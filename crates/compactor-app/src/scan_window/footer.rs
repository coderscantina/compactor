//! The key footer: the hints of the key map that apply to the selection.

use gpui::{Div, ParentElement, Styled, div, px};

use crate::actions::{self, Selection};
use crate::theme::{FOOTER_HEIGHT, Palette, TEXT_SM};
use crate::ui;

pub(super) fn render(selection: Selection, palette: &Palette) -> Div {
    // Hints that don't fit wrap onto a second line, which the fixed height hides, so a narrow
    // window drops whole hints from the end instead of clipping one.
    div()
        .h(FOOTER_HEIGHT)
        .flex_none()
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .gap_x(px(18.))
        .px(px(16.))
        .text_size(TEXT_SM)
        .text_color(palette.muted)
        .children(actions::hints(selection).map(|hint| {
            div()
                .h(FOOTER_HEIGHT)
                .flex()
                .items_center()
                .gap(px(6.))
                .child(ui::kbd(hint.keys, palette))
                .child(hint.label)
        }))
}
