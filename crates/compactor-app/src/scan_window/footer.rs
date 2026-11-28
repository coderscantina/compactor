//! The one strip under the columns: on the left what only the selection has (see `detail`), on
//! the right the keys that change what happens to it, then the keys card and the palette. A click
//! on a hint runs its action, as its key does.

use gpui::{Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};

use crate::actions::{self, Selection};
use crate::theme::{FOOTER_HEIGHT, Palette, TEXT_SM};
use crate::ui;

pub(super) fn render(summary: Div, selection: Selection, palette: &Palette) -> Div {
    div()
        .h(FOOTER_HEIGHT)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(24.))
        .px(px(16.))
        .text_size(TEXT_SM)
        .text_color(palette.muted)
        .child(summary)
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(16.))
                .children(actions::hints(selection).map(|(keys, label, action)| {
                    div()
                        .id(keys)
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .hover(|style| style.text_color(palette.text))
                        .child(ui::kbd(keys, palette))
                        .child(label)
                        .on_click(move |_, window, cx| window.dispatch_action(action(), cx))
                })),
        )
}
