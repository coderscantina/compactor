//! The Compactor app, bundled as `Compactor.app` with the binary `compactor`.
//!
//! Milestone 01 skeleton: one empty window titled "Compactor". The app quits on Cmd+Q and when
//! its last window closes.

use gpui::{
    App, Bounds, Context, KeyBinding, Menu, MenuItem, TitlebarOptions, Window, WindowBounds,
    WindowOptions, actions, div, prelude::*, px, size,
};
use gpui_component::{Root, label::Label};

actions!(compactor, [Quit]);

fn main() {
    gpui_platform::application().run(|cx| {
        gpui_component::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.set_menus([Menu::new("Compactor").items([MenuItem::action("Quit Compactor", Quit)])]);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        open_window(cx);
        cx.activate(true);
    });
}

fn open_window(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1100.), px(700.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(720.), px(420.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Compactor".into()),
                ..Default::default()
            }),
            // An unfocused window otherwise drops to 30 fps.
            inactive_frame_interval: None,
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|_| ScanWindow);
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
    .expect("the scan window opens");
}

/// The empty scan window. Milestone 03 fills it with columns.
struct ScanWindow;

impl Render for ScanWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(Label::new("Compactor"))
    }
}
