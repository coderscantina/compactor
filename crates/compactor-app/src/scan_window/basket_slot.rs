//! The fixed-width slot for the basket panel on the right of the columns. Empty until milestone
//! 04 hands it the basket view with `ScanWindow::set_basket`.

use gpui::{AnyView, Div, FontWeight, ParentElement, Styled, div, px};

use crate::theme::{BASKET_WIDTH, Palette, TEXT_SM};
use crate::ui;

#[derive(Default)]
pub(super) struct BasketSlot {
    view: Option<AnyView>,
}

impl BasketSlot {
    pub(super) fn set(&mut self, view: AnyView) {
        self.view = Some(view);
    }

    pub(super) fn render(&self, palette: &Palette) -> Div {
        let slot = div()
            .w(BASKET_WIDTH)
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(palette.hairline);
        match &self.view {
            Some(view) => slot.child(view.clone()),
            None => slot.child(empty(palette)),
        }
    }
}

/// The empty basket: what it is for and how to fill it.
fn empty(palette: &Palette) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(16.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.strong)
                .child(ui::icon("basket", px(16.), palette.muted))
                .child("Basket"),
        )
        .child(
            div()
                .text_size(TEXT_SM)
                .text_color(palette.muted)
                .child("Nothing marked. Mark a row with Space to collect it here. Nothing is removed until you apply the basket."),
        )
}
