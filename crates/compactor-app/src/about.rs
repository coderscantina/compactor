//! The About window: the icon, the name and version, what the app does, the update notice when a
//! newer release is known and a few links. One window at a time, Esc and Cmd+W close it.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, AppContext, Bounds, ClickEvent, Context, Div, FocusHandle, FontWeight, ImageSource,
    InteractiveElement, IntoElement, KeyBinding, ObjectFit, ParentElement, Render, RenderImage,
    SharedString, Stateful, StatefulInteractiveElement, Styled, StyledImage, SvgSize,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, img, point, px, size,
};
use gpui_component::Root;

use crate::actions::CloseWindow;
use crate::theme::{self, Palette, TEXT_SM, TRAFFIC_LIGHTS};
use crate::update_check::{self, REPO};

const CONTEXT: &str = "About";
const WIDTH: f32 = 400.;
/// The height with the update notice. Without it the window is `NOTICE` shorter, so the links
/// keep their distance to the description.
const HEIGHT: f32 = 420.;
/// The notice's line and its margin above.
const NOTICE: f32 = 28. + 14.;
/// The icon's box. The artwork keeps a 100 of 1024 margin, so the tile shows at about 90 px.
const ICON: f32 = 112.;
/// Two device pixels per point.
const ICON_RASTER: u32 = 224;
const ICON_SVG: &[u8] = include_bytes!("../../../packaging/macos/AppIcon.svg");
const LICENSE_PAGE: &str = "https://github.com/coderscantina/compactor/blob/main/LICENSE";

/// Binds Esc in the About window. Call once at startup.
pub fn bind(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseWindow, Some(CONTEXT))]);
}

/// Shows the About window, or brings the open one forward.
pub fn show(cx: &mut App) {
    if let Some(handle) = crate::find_window::<About>(cx) {
        crate::bring_forward(handle, cx);
        return;
    }
    let bounds = Bounds::centered(None, size(px(WIDTH), px(height(cx))), cx);
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            is_minimizable: false,
            titlebar: Some(TitlebarOptions {
                title: Some("About Compactor".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.), px(18.))),
            }),
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| About::new(window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    );
    if let Err(error) = opened {
        eprintln!("compactor: the about window didn't open: {error}");
    }
}

/// The window's height for what it shows now.
fn height(cx: &App) -> f32 {
    if update_check::available(cx).is_some() {
        HEIGHT
    } else {
        HEIGHT - NOTICE
    }
}

/// The app version as the bundle shows it: a same-day release `26.11.26-2` reads `26.11.26.2`.
fn display_version(crate_version: &str) -> String {
    crate_version.replacen('-', ".", 1)
}

/// The bundle's `Contents/Resources/Licenses` folder, when the app runs from a bundle.
fn licenses_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?.parent()?.join("Resources/Licenses");
    folder.is_dir().then_some(folder)
}

fn open_licenses(cx: &mut App) {
    match licenses_folder() {
        Some(folder) => {
            if let Err(error) = Command::new("/usr/bin/open").arg(folder).spawn() {
                eprintln!("compactor: the licenses didn't open: {error}");
            }
        }
        None => cx.open_url(LICENSE_PAGE),
    }
}

pub struct About {
    focus: FocusHandle,
    icon: Option<Arc<RenderImage>>,
    copied: bool,
}

impl About {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let renderer = cx.svg_renderer();
        let raster = SvgSize::ExactSize(size(
            gpui::DevicePixels(ICON_RASTER as i32),
            gpui::DevicePixels(ICON_RASTER as i32),
        ));
        let icon = renderer
            .parse_svg(ICON_SVG)
            .and_then(|svg| renderer.render_parsed(&svg, raster))
            .ok();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        About {
            focus,
            icon,
            copied: false,
        }
    }

    /// Copies "Compactor <version>" and says so for a moment.
    fn copy_version(&mut self, cx: &mut Context<Self>) {
        let version = display_version(env!("CARGO_PKG_VERSION"));
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(format!(
            "Compactor {version}"
        )));
        self.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The window's state in one line, for the control channel.
    #[cfg(feature = "control")]
    pub fn describe(&self, cx: &App) -> String {
        format!(
            "about version={} update={}",
            display_version(env!("CARGO_PKG_VERSION")),
            update_check::available(cx).map_or_else(|| "none".into(), |release| release.version)
        )
    }
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let wanted = px(height(cx));
        if window.viewport_size().height != wanted {
            window.resize(size(px(WIDTH), wanted));
        }
        let version = if self.copied {
            "Copied".to_string()
        } else {
            format!("Version {}", display_version(env!("CARGO_PKG_VERSION")))
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .bg(palette.canvas)
            .text_color(palette.text)
            .font_family(theme::SANS)
            .text_size(theme::TEXT_BASE)
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .child(div().h(px(40.)).flex_none().w(TRAFFIC_LIGHTS))
            .child(match &self.icon {
                Some(icon) => img(ImageSource::Render(icon.clone()))
                    .size(px(ICON))
                    .flex_none()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                None => div().size(px(ICON)).into_any_element(),
            })
            .child(
                div()
                    .mt(px(14.))
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.strong)
                    .child("Compactor"),
            )
            .child(
                div()
                    .id("version")
                    .mt(px(4.))
                    .text_size(TEXT_SM)
                    .text_color(palette.muted)
                    .cursor_pointer()
                    .hover({
                        let text = palette.text;
                        move |style| style.text_color(text)
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_version(cx)))
                    .child(version),
            )
            .child(
                div()
                    .mt(px(18.))
                    .px(px(24.))
                    .text_center()
                    .text_size(TEXT_SM)
                    .text_color(palette.text)
                    .child("See where disk space goes and remove what you mark."),
            )
            .children(
                update_check::notice(&palette, cx)
                    .map(|notice| notice.mt(px(NOTICE - 28.)).px(px(0.))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .text_size(TEXT_SM)
                    .child(link("GitHub", &palette, |cx| cx.open_url(REPO)))
                    .child(link("Release notes", &palette, |cx| {
                        cx.open_url(&format!("{REPO}/releases"));
                    }))
                    .child(link("Report an issue", &palette, |cx| {
                        cx.open_url(&format!("{REPO}/issues/new/choose"));
                    }))
                    .child(link("Licenses", &palette, open_licenses)),
            )
            .child(
                div()
                    .mt(px(14.))
                    .mb(px(20.))
                    .text_size(px(12.))
                    .text_color(palette.muted)
                    .child("MIT license \u{b7} \u{a9} 2026 Coder's Cantina"),
            )
    }
}

/// A quiet text link: muted, in body ink on hover.
fn link(
    label: &'static str,
    palette: &Palette,
    open: impl Fn(&mut App) + 'static,
) -> Stateful<Div> {
    let hover = palette.strong;
    div()
        .id(SharedString::from(label))
        .cursor_pointer()
        .text_color(palette.muted)
        .hover(move |style| style.text_color(hover))
        .on_click(move |_: &ClickEvent, _, cx| open(cx))
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::display_version;

    #[test]
    fn a_same_day_release_shows_a_dot() {
        assert_eq!(display_version("26.11.26"), "26.11.26");
        assert_eq!(display_version("26.11.26-2"), "26.11.26.2");
    }
}
