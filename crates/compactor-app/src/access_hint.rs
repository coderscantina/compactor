//! The Full Disk Access hint: a quiet strip under a scan window's header, shown once a scan has
//! ended with blocked folders while the app lacks Full Disk Access. "Grant Full Disk Access"
//! opens the settings pane and hides the strip for this run, "Don't show again" hides it for
//! good. The palette runs both as [`GrantFullDiskAccess`] and [`HideAccessHint`].

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, ClickEvent, Div, FontWeight, InteractiveElement, ParentElement, Stateful,
    StatefulInteractiveElement, Styled, actions, div, px,
};

use crate::platform::full_disk_access;
use crate::prefs;
use crate::scan_window::ScanWindow;
use crate::theme::{Palette, RADIUS, TEXT_SM};
use crate::ui;

/// Read once: macOS applies a new grant to a running app only after a restart.
static GRANTED: LazyLock<bool> = LazyLock::new(|| full_disk_access::granted(&prefs::home()));
/// The settings pane was opened in this run.
static OPENED: AtomicBool = AtomicBool::new(false);

const HEIGHT: f32 = 40.;

actions!(compactor, [GrantFullDiskAccess, HideAccessHint]);

/// Whether this window shows the strip: its scan ended with blocked folders, the app lacks Full
/// Disk Access, and the user hasn't opened the pane or hidden the hint.
pub fn shows(window: &ScanWindow, cx: &App) -> bool {
    !window.is_scanning()
        && prefs::get(cx).access_hint
        && !OPENED.load(Ordering::Relaxed)
        && window.scan().read().blocked_count() > 0
        && !*GRANTED
}

/// Opens the Full Disk Access pane and hides the strip for this run.
pub fn grant(cx: &mut App) {
    OPENED.store(true, Ordering::Relaxed);
    cx.open_url(full_disk_access::SETTINGS_URL);
    cx.refresh_windows();
}

/// Hides the strip for good.
pub fn hide(cx: &mut App) {
    prefs::update(cx, |prefs| prefs.access_hint = false);
}

/// The strip, when it applies to this window.
pub fn render(window: &ScanWindow, palette: &Palette, cx: &App) -> Option<Div> {
    if !shows(window, cx) {
        return None;
    }
    Some(
        div()
            .h(px(HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .border_t_1()
            .border_color(palette.hairline)
            .text_size(TEXT_SM)
            .child(ui::icon("lock", px(14.), palette.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.text)
                    .child("Full Disk Access lets Compactor read most blocked folders."),
            )
            .child(
                button("grant", "Grant Full Disk Access")
                    .bg(palette.raised)
                    .border_1()
                    .border_color(palette.hairline)
                    .text_color(palette.strong)
                    .hover(|style| style.bg(palette.selection))
                    .on_click(|_: &ClickEvent, _, cx| grant(cx)),
            )
            .child(
                button("dismiss", "Don't show again")
                    .text_color(palette.muted)
                    .hover(|style| style.text_color(palette.text))
                    .on_click(|_: &ClickEvent, _, cx| hide(cx)),
            ),
    )
}

fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(RADIUS)
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}
