//! The notice when a window with an unapplied basket closes or the app quits with one: Esc keeps
//! the window and the basket, Enter discards it and goes on.

use crate::root::Dialogs;
use gpui::{
    App, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};

use super::parts::{self, Tone};
use super::preview::{buttons, title};
use super::{Cancel, Confirm, DIALOG, Dialogue};
use crate::theme;

type OnGo = Box<dyn Fn(&mut Window, &mut App)>;

pub(super) struct Notice {
    title: &'static str,
    line: String,
    body: String,
    go: &'static str,
    on_go: OnGo,
    focus: FocusHandle,
}

impl Notice {
    pub(super) fn new(
        title: &'static str,
        line: String,
        body: String,
        go: &'static str,
        on_go: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> Self {
        Notice {
            title,
            line,
            body,
            go,
            on_go: Box::new(on_go),
            focus: cx.focus_handle(),
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        (self.on_go)(window, cx);
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
    }
}

impl Dialogue for Notice {
    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn click_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel(&Cancel, window, cx);
    }
}

impl Render for Notice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        div()
            .key_context(DIALOG)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .font_family(theme::SANS)
            .text_size(theme::TEXT_BASE)
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(title(self.title, self.line.clone(), &palette))
            .child(div().text_color(palette.text).child(self.body.clone()))
            .child(buttons(
                parts::button("keep", "Keep", "esc", Tone::Quiet, &palette)
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(&Cancel, window, cx))),
                parts::button("discard", self.go, "↩", Tone::Primary, &palette).on_click(
                    cx.listener(|this, _, window, cx| this.confirm(&Confirm, window, cx)),
                ),
            ))
    }
}
