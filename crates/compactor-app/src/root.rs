//! The root view of every window: the window's own view, the window-wide text style and the one
//! dialog the basket shows above the view.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    Animation, AnimationExt, AnyView, App, AppContext, BoxShadow, Context, Entity, FocusHandle,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, ease_out_quint, hsla, point,
    prelude::FluentBuilder, px,
};

use crate::theme::{self, Mode, RADIUS, TEXT_BASE, TEXT_SM, TITLE_BAR_HEIGHT};

/// How long a dialog fades in and out.
const FADE: Duration = Duration::from_millis(180);
const DIALOG_RADIUS: gpui::Pixels = px(8.);
/// What a dialog keeps clear of the window's edges.
const MARGIN: gpui::Pixels = px(16.);
const PADDING: gpui::Pixels = px(16.);
/// What a dialog's frame takes of the window's height: both margins, both paddings, the border.
pub const DIALOG_FRAME: gpui::Pixels = px(2. * 16. + 2. * 16. + 2.);

/// What a click outside a dialog runs.
pub type OnOutside = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct Root {
    view: AnyView,
    dialog: Option<Dialog>,
    /// Counts dialogs, so each one animates under its own id and a late removal finds its own.
    serial: usize,
}

struct Dialog {
    view: AnyView,
    width: gpui::Pixels,
    /// What a click outside the dialog does. The dialog decides, as it does for Esc.
    on_outside: OnOutside,
    /// Where focus returns when the dialog closes.
    restore: Option<FocusHandle>,
    serial: usize,
    closing: bool,
}

impl Root {
    pub fn new(view: impl Into<AnyView>, _: &mut Window, _: &mut Context<Self>) -> Root {
        Root {
            view: view.into(),
            dialog: None,
            serial: 0,
        }
    }

    pub fn view(&self) -> &AnyView {
        &self.view
    }

    fn open(
        &mut self,
        view: AnyView,
        width: gpui::Pixels,
        on_outside: OnOutside,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.serial += 1;
        let restore = match self.dialog.take() {
            // A dialog that replaces another hands focus back to where the first one found it.
            Some(dialog) if !dialog.closing => dialog.restore,
            _ => window.focused(cx),
        };
        self.dialog = Some(Dialog {
            view,
            width,
            on_outside,
            restore,
            serial: self.serial,
            closing: false,
        });
        window.focus(focus, cx);
        cx.notify();
    }

    /// Fades the dialog out and gives focus back.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.as_mut().filter(|dialog| !dialog.closing) else {
            return;
        };
        if let Some(focus) = dialog.restore.take() {
            window.focus(&focus, cx);
        }
        if cx.reduce_motion() {
            self.dialog = None;
            cx.notify();
            return;
        }
        dialog.closing = true;
        let serial = dialog.serial;
        cx.spawn(async move |root, cx| {
            cx.background_executor().timer(FADE).await;
            root.update(cx, |root, cx| {
                if root.dialog.as_ref().is_some_and(|d| d.serial == serial) {
                    root.dialog = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_dialog(dialog: &Dialog, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let viewport = window.viewport_size();
        let width = dialog.width.min((viewport.width - MARGIN * 2.).max(px(0.)));
        let closing = dialog.closing;
        let on_outside = dialog.on_outside.clone();
        let scrim = match palette.mode {
            Mode::Dark => hsla(0., 0., 0., 0.2),
            Mode::Light => hsla(0., 0., 0., 0.05),
        };
        let surface = div()
            .id("dialog-surface")
            .flex_shrink_0()
            .max_h_full()
            .min_h(px(96.))
            .w(width)
            .flex()
            .flex_col()
            .py(PADDING)
            .bg(palette.float)
            .border_1()
            .border_color(palette.hairline)
            .rounded(DIALOG_RADIUS)
            .shadow(shadow())
            .when(!closing, |this| this.occlude())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("dialog-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(PADDING)
                    .child(dialog.view.clone()),
            );
        let (from, to) = if closing { (1., 0.) } else { (0., 1.) };
        let id = (
            if closing { "dialog-out" } else { "dialog-in" },
            dialog.serial,
        );
        div()
            .id("dialog-layer")
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .py(MARGIN)
            .bg(scrim)
            .when(!closing, |layer| {
                layer
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                        // The strip under the title bar moves the window, as the header does.
                        if event.position.y < TITLE_BAR_HEIGHT {
                            window.start_window_move();
                        } else {
                            on_outside(window, cx);
                        }
                    })
            })
            // Sits a tenth of the window down, moving up to the margin when the dialog is tall.
            .child(
                div()
                    .flex_shrink(1.)
                    .min_h_0()
                    .h(viewport.height / 10. - MARGIN),
            )
            .child(surface)
            .with_animation(
                id,
                Animation::new(if cx.reduce_motion() {
                    Duration::ZERO
                } else {
                    FADE
                })
                .with_easing(ease_out_quint()),
                move |layer, delta| {
                    let visibility = from + (to - from) * delta;
                    layer.opacity(visibility)
                },
            )
    }
}

/// The dialog's two-layer drop shadow.
fn shadow() -> Vec<BoxShadow> {
    [(20., 25., -5.), (8., 10., -6.)]
        .into_iter()
        .map(|(y, blur, spread)| BoxShadow {
            color: hsla(0., 0., 0., 0.1),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        })
        .collect()
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(TEXT_BASE);
        let palette = theme::palette(cx);
        div()
            .size_full()
            .relative()
            .font_family(theme::SANS)
            .bg(palette.canvas)
            .text_color(palette.text)
            .child(self.view.clone())
            .children(
                self.dialog
                    .as_ref()
                    .map(|dialog| Self::render_dialog(dialog, window, cx)),
            )
    }
}

/// The dialog of a window's [`Root`].
pub trait Dialogs {
    /// Shows `view` above the window's view and focuses `focus`. A click outside runs
    /// `on_outside`. Replaces a dialog already open.
    fn open_dialog(
        &mut self,
        view: AnyView,
        width: gpui::Pixels,
        on_outside: OnOutside,
        focus: &FocusHandle,
        cx: &mut App,
    );
    fn close_dialog(&mut self, cx: &mut App);
    /// Whether a dialog is open and not on its way out.
    fn has_active_dialog(&mut self, cx: &mut App) -> bool;
}

fn root_of(window: &Window) -> Option<Entity<Root>> {
    window.root::<Root>().flatten()
}

impl Dialogs for Window {
    fn open_dialog(
        &mut self,
        view: AnyView,
        width: gpui::Pixels,
        on_outside: OnOutside,
        focus: &FocusHandle,
        cx: &mut App,
    ) {
        if let Some(root) = root_of(self) {
            root.update(cx, |root, cx| {
                root.open(view, width, on_outside, focus, self, cx)
            });
        }
    }

    fn close_dialog(&mut self, cx: &mut App) {
        if let Some(root) = root_of(self) {
            root.update(cx, |root, cx| root.close(self, cx));
        }
    }

    fn has_active_dialog(&mut self, cx: &mut App) -> bool {
        root_of(self).is_some_and(|root| {
            root.read(cx)
                .dialog
                .as_ref()
                .is_some_and(|dialog| !dialog.closing)
        })
    }
}

/// A one-line tooltip, for `.tooltip(|_, cx| Tooltip::view(text, cx))`.
pub struct Tooltip(SharedString);

impl Tooltip {
    pub fn view(text: SharedString, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip(text)).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        // The margin keeps the tooltip off the pointer.
        div().child(
            div()
                .m_3()
                .py_0p5()
                .px_2()
                .font_family(theme::SANS)
                .text_size(TEXT_SM)
                .text_color(palette.text)
                .bg(palette.float)
                .border_1()
                .border_color(palette.hairline)
                .rounded(RADIUS)
                .shadow_md()
                .child(self.0.clone()),
        )
    }
}
