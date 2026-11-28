//! The floating card the command palette, find and go to path open over the columns: a text
//! field on top and the tool's list or message under it. One is open at a time. Esc closes it and
//! gives the keyboard back to what had it before.
//!
//! The card is not inside the columns' key context, so single-letter keys type into its field.
//! Up, Down and Enter in the field move and choose in the list, Tab is the tool's to take.
//!
//! A text field owns Cmd+C and Cmd+Enter, which would copy the selection's path and apply the
//! basket in the columns. In a field they only copy text and submit the field.

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, Styled, Subscription, Window, div, prelude::FluentBuilder,
    px,
};

use super::ScanWindow;
use super::find::Find;
use super::goto::GoTo;
use super::palette::Palette;
use crate::text_field::{FieldTab, MoveDown, MoveUp, TextField, TextFieldEvent};
use crate::theme::{self, TEXT_SM, TITLE_BAR_HEIGHT};

pub(super) enum Kind {
    Palette(Palette),
    Find(Find),
    GoTo(GoTo),
}

pub(super) struct Overlay {
    pub(super) kind: Kind,
    /// Focused again when the overlay closes without moving the selection.
    back: FocusHandle,
    /// The field's text at the last change. Enter can report a change that changed nothing.
    text: String,
}

/// The card's width when the window has room for it.
const WIDTH: Pixels = px(560.);
/// The field row on top of the card.
pub(super) const FIELD_HEIGHT: Pixels = px(44.);

/// A text field for an overlay, its events routed to [`ScanWindow::field_event`].
pub(super) fn field(
    placeholder: &'static str,
    value: &str,
    window: &mut Window,
    cx: &mut Context<ScanWindow>,
) -> (Entity<TextField>, Subscription) {
    let input = cx.new(|cx| TextField::new(placeholder, window, cx).with_value(value));
    let subscription = watch(&input, window, cx);
    (input, subscription)
}

/// Routes a field's events to [`ScanWindow::field_event`].
pub(super) fn watch(
    input: &Entity<TextField>,
    window: &mut Window,
    cx: &mut Context<ScanWindow>,
) -> Subscription {
    cx.subscribe_in(input, window, |this, input, event, window, cx| {
        this.field_event(input, event, window, cx);
    })
}

pub(super) fn text(input: &Entity<TextField>, cx: &App) -> String {
    input.read(cx).text().to_string()
}

impl ScanWindow {
    /// Opens an overlay and focuses its field. Replacing an open one keeps where the keyboard
    /// returns to.
    pub(super) fn open_overlay(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.close_keys(window, cx);
        let back = match self.overlay.take() {
            Some(open) => open.back,
            None => window.focused(cx).unwrap_or_else(|| self.focus.clone()),
        };
        let input = match &kind {
            Kind::Palette(palette) => palette.input.clone(),
            Kind::Find(find) => find.input.clone(),
            Kind::GoTo(goto) => goto.input.clone(),
        };
        let text = text(&input, cx);
        self.overlay = Some(Overlay { kind, back, text });
        input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    /// Closes the overlay and focuses what had focus before. `false` when none was open.
    pub(super) fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(overlay) = self.overlay.take() else {
            return false;
        };
        window.focus(&overlay.back, cx);
        cx.notify();
        true
    }

    /// Drops the overlay without moving the keyboard, for what opens over it and takes the
    /// keyboard itself, such as a lens. Its field would otherwise get the keyboard back later,
    /// hidden under the lens.
    pub(crate) fn drop_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = None;
        cx.notify();
    }

    /// Closes the overlay after it moved the selection, with the keyboard on the columns, and the
    /// lens if it covers them.
    pub(super) fn close_overlay_to_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        self.close_lens(window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Text changes, Enter and blur in any field of the window.
    fn field_event(
        &mut self,
        input: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.filter_field_event(input, event, window, cx) {
            return;
        }
        let Some(overlay) = &mut self.overlay else {
            return;
        };
        match event {
            TextFieldEvent::Change => {
                let now = text(input, cx);
                if now == overlay.text {
                    return;
                }
                match &mut overlay.kind {
                    Kind::Palette(palette) => palette.query_changed(cx),
                    Kind::Find(find) => find.query_changed(cx),
                    Kind::GoTo(goto) => {
                        if let Some(restarted) = goto.edited(&now) {
                            overlay.text = restarted.clone();
                            input.update(cx, |input, cx| input.set_value(&restarted, window, cx));
                            cx.notify();
                            return;
                        }
                    }
                }
                overlay.text = now;
            }
            TextFieldEvent::Submit => match &overlay.kind {
                Kind::Palette(_) => self.run_palette_selection(window, cx),
                Kind::Find(_) => self.jump_to_find_selection(window, cx),
                Kind::GoTo(_) => self.go_to_typed_path(window, cx),
            },
            _ => return,
        }
        cx.notify();
    }

    fn overlay_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        match self.overlay.as_mut().map(|overlay| &mut overlay.kind) {
            Some(Kind::Palette(palette)) => palette.move_by(delta),
            Some(Kind::Find(find)) => find.move_by(delta),
            _ => return,
        }
        cx.notify();
    }

    /// A line for the control channel: which overlay is open, its text and its list.
    pub(super) fn describe_overlay(&self, cx: &App) -> String {
        let filter = self
            .navigator
            .active_column()
            .filter()
            .map(|filter| format!(" filter={filter:?}"))
            .unwrap_or_default();
        let overlay = match self.overlay.as_ref().map(|overlay| &overlay.kind) {
            None => String::new(),
            Some(Kind::Palette(palette)) => palette.describe(cx),
            Some(Kind::Find(find)) => find.describe(&self.scan.read(), cx),
            Some(Kind::GoTo(goto)) => goto.describe(cx),
        };
        let lens = if self.lens_open() { " lens=open" } else { "" };
        format!("{filter}{lens}{overlay}")
    }
}

/// The open overlay over the whole window, or nothing.
pub(super) fn render(
    this: &ScanWindow,
    window: &mut Window,
    cx: &mut Context<ScanWindow>,
) -> Option<AnyElement> {
    let overlay = this.overlay.as_ref()?;
    let colors = theme::palette(cx);
    let viewport = window.viewport_size();
    // The list gets what is left under the header, the field and a margin at the bottom.
    let list_height = (viewport.height - TITLE_BAR_HEIGHT - FIELD_HEIGHT - px(40.)).max(px(108.));
    let (input, body) = match &overlay.kind {
        Kind::Palette(palette) => (&palette.input, palette.render(list_height, &colors, cx)),
        Kind::Find(find) => (&find.input, find.render(this, list_height, &colors, cx)),
        Kind::GoTo(goto) => (&goto.input, goto.render(&colors)),
    };
    let card = div()
        .w(WIDTH.min(viewport.width - px(32.)))
        .flex()
        .flex_col()
        .bg(colors.float)
        .border_1()
        .border_color(colors.hairline)
        .rounded(theme::RADIUS)
        .shadow_lg()
        .overflow_hidden()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
            this.overlay_move(-1, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
            this.overlay_move(1, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|this, _: &FieldTab, window, cx| {
            if let Some(Overlay {
                kind: Kind::GoTo(_),
                ..
            }) = &this.overlay
            {
                this.complete_typed_path(window, cx);
            }
            cx.stop_propagation();
        }))
        .child(
            div()
                .h(FIELD_HEIGHT)
                .flex_none()
                .flex()
                .items_center()
                .px(px(6.))
                .when(body.is_some(), |row| {
                    row.border_b_1().border_color(colors.hairline)
                })
                .child(input.clone()),
        )
        .children(body);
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
                cx.listener(|this, _, window, cx| {
                    this.close_overlay(window, cx);
                }),
            )
            .child(card)
            .into_any_element(),
    )
}

/// A quiet line in a card, for counts, hints and errors.
pub(super) fn note(text: impl Into<gpui::SharedString>, color: gpui::Rgba) -> gpui::Div {
    div()
        .px(px(16.))
        .py(px(10.))
        .text_size(TEXT_SM)
        .text_color(color)
        .child(text.into())
}

/// A key map entry such as `cmd-shift-g` as macOS writes it: `⇧⌘G`.
pub(super) fn glyphs(keys: &str) -> String {
    let mut parts: Vec<&str> = keys.split('-').collect();
    let key = match parts.pop() {
        Some("") => "-",
        Some(key) => key,
        None => return String::new(),
    };
    let mut out = String::new();
    for (modifier, glyph) in [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("cmd", "⌘")] {
        if parts.contains(&modifier) {
            out.push_str(glyph);
        }
    }
    let key = match key {
        "up" => "↑".to_string(),
        "down" => "↓".to_string(),
        "left" => "←".to_string(),
        "right" => "→".to_string(),
        "enter" => "↩".to_string(),
        "escape" => "Esc".to_string(),
        "space" => "Space".to_string(),
        "tab" => "Tab".to_string(),
        key => key.to_uppercase(),
    };
    out.push_str(&key);
    out
}

#[cfg(test)]
mod tests {
    use super::glyphs;

    #[test]
    fn key_map_entries_read_as_macos_writes_them() {
        assert_eq!(glyphs("cmd-shift-g"), "⇧⌘G");
        assert_eq!(glyphs("cmd-k"), "⌘K");
        assert_eq!(glyphs("y"), "Y");
        assert_eq!(glyphs("/"), "/");
        assert_eq!(glyphs("cmd-enter"), "⌘↩");
        assert_eq!(glyphs("escape"), "Esc");
    }
}
