//! The fixed-width slot for the basket panel on the right of the columns, and the window's
//! basket actions. `basket::attach` fills the slot with `ScanWindow::set_basket`.

use gpui::{Context, Div, Entity, ParentElement, Styled, Window, div};

use super::ScanWindow;
use crate::actions::{ApplyBasket, CloseWindow, FocusBasket, ToggleMark};
use crate::basket::{self, BasketPanel, ClearBasket, TogglePermanent};
use crate::theme::{BASKET_WIDTH, Palette};

#[derive(Default)]
pub(super) struct BasketSlot {
    panel: Option<Entity<BasketPanel>>,
}

impl BasketSlot {
    pub(super) fn set(&mut self, panel: Entity<BasketPanel>) {
        self.panel = Some(panel);
    }

    pub(super) fn render(&self, palette: &Palette) -> Div {
        div()
            .w(BASKET_WIDTH)
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(palette.hairline)
            .children(self.panel.clone())
    }
}

impl ScanWindow {
    /// The window's basket.
    pub fn basket(&self) -> Option<&Entity<BasketPanel>> {
        self.basket.panel.as_ref()
    }

    /// Space marks or unmarks the selected entry.
    pub(super) fn toggle_mark(&mut self, _: &ToggleMark, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(panel)) = (self.selected_entry(), self.basket.panel.clone()) else {
            return;
        };
        let tree = self.scan.read();
        panel.update(cx, |panel, cx| panel.toggle(&tree, id, cx));
    }

    /// B moves focus into the basket when it holds items.
    pub(crate) fn focus_basket(
        &mut self,
        _: &FocusBasket,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = &self.basket.panel {
            panel.update(cx, |panel, cx| panel.focus_in(window, cx));
        }
    }

    /// Cmd+Enter opens the preview.
    pub(super) fn review_basket(
        &mut self,
        _: &ApplyBasket,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = self.basket.panel.clone() {
            basket::review(panel, cx.weak_entity(), window, cx);
        }
    }

    /// From the palette: switches the whole basket between the Trash and delete for good, as P
    /// does in the preview.
    pub(super) fn toggle_permanent(
        &mut self,
        _: &TogglePermanent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = &self.basket.panel {
            panel.update(cx, |panel, cx| panel.toggle_permanent(cx));
        }
    }

    /// From the palette: unmarks everything.
    pub(super) fn clear_basket(
        &mut self,
        _: &ClearBasket,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(panel) = &self.basket.panel {
            // An empty panel has nothing to hold the keyboard for.
            if panel.read(cx).is_focused(window) {
                window.focus(&self.focus, cx);
            }
            panel.update(cx, |panel, cx| panel.clear(cx));
        }
    }

    /// Cmd+W closes the window, after the notice when the basket holds items.
    pub(super) fn close_window(
        &mut self,
        _: &CloseWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The notice reads this window's view, so it runs once the action is done.
        window.defer(cx, |window, cx| {
            if basket::may_close(window, cx) {
                window.remove_window();
            }
        });
    }

    /// After Apply removed entries from the tree: re-read it and keep the selection on the next
    /// row, or on the parent when the column emptied.
    pub(crate) fn entries_removed(&mut self, cx: &mut Context<Self>) {
        {
            let tree = self.scan.read();
            self.navigator.refresh(&tree, true);
            if self.navigator.active_column().is_empty() {
                self.navigator.back();
            }
        }
        self.tree_changed(cx);
        self.after_move(cx);
    }
}
