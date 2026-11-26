//! Design tokens from `docs/design.md`: a palette per appearance named by role, the accent
//! presets, sizes, the embedded Geist fonts and Hugeicons icons, and gpui-component restyled with
//! them.
//!
//! Views read colors with [`palette`] on every render, so a change of the system appearance, the
//! appearance preference or the accent shows in every window at once.

use std::borrow::Cow;

use gpui::{App, AssetSource, Global, Hsla, Pixels, Rgba, SharedString, WindowAppearance, px};
use gpui_component::{Theme as ComponentTheme, ThemeMode};

const fn hex(rgb: u32) -> Rgba {
    hexa(rgb, 1.0)
}

const fn hexa(rgb: u32, a: f32) -> Rgba {
    Rgba {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a,
    }
}

/// Colors by role. Surfaces closer to the viewer are lighter, in both appearances.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub mode: Mode,
    /// The window behind everything: title bar, strips, the bottom strip.
    pub frame: Rgba,
    /// The columns and the basket panel.
    pub canvas: Rgba,
    /// Cards and wells on the canvas.
    pub raised: Rgba,
    /// Popovers, menus, dialogs.
    pub float: Rgba,
    /// Dividers between columns and around panels.
    pub hairline: Rgba,
    pub text: Rgba,
    /// The selected row's name and figures that lead, such as a panel's total.
    pub strong: Rgba,
    /// Sizes at the right of a list row: quieter than the names, so a column of sizes doesn't
    /// outshout them.
    pub figure: Rgba,
    /// Labels, quiet states, secondary figures, the text of a badge.
    pub muted: Rgba,
    /// The 1 px outline of a badge. A badge has no fill.
    pub badge_border: Rgba,
    /// Empty cells and disabled text.
    pub faint: Rgba,
    /// The selected row in the focused column.
    pub selection: Rgba,
    /// The selected row in the other columns.
    pub selection_quiet: Rgba,
    /// Hovered rows.
    pub hover: Rgba,
    /// Keyboard hints in the bottom strip.
    pub kbd: Rgba,
    pub kbd_text: Rgba,
    pub danger: Rgba,
    /// The bordered text field's fill.
    pub field: Rgba,
    /// The bordered text field's border while it has no focus.
    pub field_border: Rgba,
    pub accent: Accent,
    /// The button of a permanent delete. Takes a white label.
    pub danger_fill: Rgba,
}

/// The accent of one preset in one appearance.
#[derive(Clone, Copy, Debug)]
pub struct Accent {
    /// Size bars and the picker's volume bars. At least 3:1 on the canvas and the selection.
    pub bar: Rgba,
    /// Marks, the Apply button and other filled accent surfaces.
    pub fill: Rgba,
    /// Text and icons on `fill`, chosen for contrast.
    pub on_fill: Rgba,
    /// The ring around a focused text field: `fill` at 45 percent.
    pub ring: Rgba,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

/// What the user picks in the settings, stored in the preferences.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AccentPreset {
    #[default]
    Orange,
    Amber,
    Emerald,
    Cyan,
}

impl AccentPreset {
    pub const ALL: [AccentPreset; 4] = [
        AccentPreset::Orange,
        AccentPreset::Amber,
        AccentPreset::Emerald,
        AccentPreset::Cyan,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AccentPreset::Orange => "Orange",
            AccentPreset::Amber => "Amber",
            AccentPreset::Emerald => "Emerald",
            AccentPreset::Cyan => "Cyan",
        }
    }

    /// Orange takes a white label, so its fill is a darker orange than its bars. The others take
    /// near-black.
    pub fn colors(self, mode: Mode) -> Accent {
        let dark = mode == Mode::Dark;
        let ink = hex(0x15110a);
        let (bar, fill, on_fill) = match self {
            AccentPreset::Orange => (
                if dark { hex(0xff7a1a) } else { hex(0xdc4d06) },
                hex(0xc2410c),
                hex(0xffffff),
            ),
            AccentPreset::Amber => (
                if dark { hex(0xfbbf24) } else { hex(0xc2620a) },
                hex(0xf59e0b),
                ink,
            ),
            AccentPreset::Emerald => (
                if dark { hex(0x34d399) } else { hex(0x058a5f) },
                hex(0x10b981),
                ink,
            ),
            AccentPreset::Cyan => (
                if dark { hex(0x22d3ee) } else { hex(0x0a7fa0) },
                hex(0x06b6d4),
                ink,
            ),
        };
        Accent {
            bar,
            fill,
            on_fill,
            ring: Rgba { a: 0.45, ..fill },
        }
    }
}

impl Palette {
    pub fn new(mode: Mode, accent: AccentPreset) -> Palette {
        let accent = accent.colors(mode);
        match mode {
            Mode::Dark => Palette {
                mode,
                frame: hex(0x0c0d0f),
                canvas: hex(0x131518),
                raised: hex(0x1a1d21),
                float: hex(0x23272c),
                hairline: hex(0x23262b),
                text: hex(0xdfe3e8),
                strong: hex(0xf6f7f9),
                figure: hex(0x9aa2ae),
                muted: hex(0x8d95a1),
                badge_border: hex(0x353a42),
                faint: hex(0x4d535c),
                selection: hex(0x2a2e35),
                selection_quiet: hex(0x1f2227),
                hover: hex(0x1a1d21),
                kbd: hex(0x22252b),
                kbd_text: hex(0xa6aeba),
                danger: hex(0xff6b63),
                field: hexa(0xffffff, 0.035),
                field_border: hex(0x2f2f2f),
                accent,
                danger_fill: hex(0xc8281e),
            },
            Mode::Light => Palette {
                mode,
                frame: hex(0xeceef1),
                canvas: hex(0xf8f9fa),
                raised: hex(0xffffff),
                float: hex(0xffffff),
                hairline: hex(0xdfe2e6),
                text: hex(0x24282e),
                strong: hex(0x0b0d10),
                figure: hex(0x4f5762),
                muted: hex(0x5d6570),
                badge_border: hex(0xcdd1d7),
                faint: hex(0xa8afb8),
                selection: hex(0xdfe3e8),
                selection_quiet: hex(0xebedf0),
                hover: hex(0xf0f2f4),
                kbd: hex(0xdfe2e6),
                kbd_text: hex(0x4a515b),
                danger: hex(0xb42318),
                field: hex(0xf8f9fa),
                field_border: hex(0xe5e5e5),
                accent,
                danger_fill: hex(0xc8281e),
            },
        }
    }
}

pub const SANS: &str = "Geist";
/// Body text, values and table text.
pub const TEXT_BASE: Pixels = px(15.);
/// Secondary lines: progress, figures under a value, the bottom strip.
pub const TEXT_SM: Pixels = px(13.);
/// A badge on a row, such as a rule's tag.
pub const TEXT_BADGE: Pixels = px(11.);
pub const RADIUS: Pixels = px(6.);
pub const ICON_SM: Pixels = px(14.);

/// One row everywhere in the scan window: the columns, the lens, the palette, find, the rules
/// view and the basket list. One line of 15 px text.
pub const ROW_HEIGHT: Pixels = px(28.);
/// A column's width until the user sets one. Two columns and the basket fill the 720 px minimum
/// width exactly.
pub const COLUMN_WIDTH: Pixels = px(252.);
/// The narrowest and widest a column can be dragged or fitted.
pub const COLUMN_MIN_WIDTH: Pixels = px(160.);
pub const COLUMN_MAX_WIDTH: Pixels = px(640.);
/// How far Widen column and Narrow column move a column's edge.
pub const COLUMN_STEP: Pixels = px(24.);
/// The size cell on the right of a column row: room for "999.9 MB" in tabular figures.
pub const SIZE_CELL_WIDTH: Pixels = px(76.);
pub const BASKET_WIDTH: Pixels = px(216.);
/// The picker's and the settings' header.
pub const HEADER_HEIGHT: Pixels = px(52.);
/// The scan window's one-line title bar with the breadcrumb.
pub const TITLE_BAR_HEIGHT: Pixels = px(40.);
/// The scan window's strip under the columns, and the picker's footer.
pub const FOOTER_HEIGHT: Pixels = px(32.);
/// Room for the window buttons in the transparent title bar.
pub const TRAFFIC_LIGHTS: Pixels = px(84.);
/// An item of the basket preview: name and size over its folder.
pub const BASKET_ROW_HEIGHT: Pixels = px(48.);

/// The theme of the app: what the user picked and what the system shows.
pub struct Theme {
    pub appearance: Appearance,
    pub accent: AccentPreset,
    system: Mode,
    palette: Palette,
}

impl Global for Theme {}

impl Theme {
    pub fn mode(&self) -> Mode {
        match self.appearance {
            Appearance::System => self.system,
            Appearance::Dark => Mode::Dark,
            Appearance::Light => Mode::Light,
        }
    }
}

/// The current palette.
pub fn palette(cx: &App) -> Palette {
    cx.global::<Theme>().palette
}

/// Follows the system appearance. Windows call it when theirs changes.
pub fn system_changed(appearance: WindowAppearance, cx: &mut App) {
    let mode = match appearance {
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
        WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
    };
    if cx.global::<Theme>().system != mode {
        cx.global_mut::<Theme>().system = mode;
        apply(cx);
    }
}

/// Sets the appearance preference, for milestone 06's settings and the control channel.
pub fn set_appearance(appearance: Appearance, cx: &mut App) {
    cx.global_mut::<Theme>().appearance = appearance;
    apply(cx);
}

/// Sets the accent preset, for milestone 06's settings.
pub fn set_accent(accent: AccentPreset, cx: &mut App) {
    cx.global_mut::<Theme>().accent = accent;
    apply(cx);
}

/// Loads the fonts and sets the theme for the system appearance at launch.
pub fn init(appearance: WindowAppearance, cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Geist-SemiBold.ttf")),
    ];
    cx.text_system()
        .add_fonts(fonts)
        .expect("the embedded fonts load");
    // Also binds gpui-component's `Input` keys. They stay inert: our field's context is `TextField`.
    gpui_component::init(cx);
    cx.set_global(Theme {
        appearance: Appearance::System,
        accent: AccentPreset::default(),
        system: Mode::Dark,
        palette: Palette::new(Mode::Dark, AccentPreset::default()),
    });
    system_changed(appearance, cx);
    apply(cx);
}

/// Rebuilds the palette, restyles gpui-component with it and redraws every window.
fn apply(cx: &mut App) {
    let theme = cx.global::<Theme>();
    let mode = theme.mode();
    let palette = Palette::new(mode, theme.accent);
    cx.global_mut::<Theme>().palette = palette;

    let component_mode = match mode {
        Mode::Dark => ThemeMode::Dark,
        Mode::Light => ThemeMode::Light,
    };
    ComponentTheme::change(component_mode, None, cx);
    ComponentTheme::update(cx, |theme| {
        theme.font_family = SANS.into();
        theme.font_size = TEXT_BASE;
        theme.radius = RADIUS;
        theme.shadow = false;
        let colors = &mut theme.colors;
        let hsla = |rgba: Rgba| -> Hsla { rgba.into() };
        colors.background = hsla(palette.canvas);
        colors.foreground = hsla(palette.text);
        colors.border = hsla(palette.hairline);
        colors.muted = hsla(palette.raised);
        colors.muted_foreground = hsla(palette.muted);
        colors.popover = hsla(palette.float);
        colors.popover_foreground = hsla(palette.text);
        colors.primary = hsla(palette.accent.fill);
        colors.primary_foreground = hsla(palette.accent.on_fill);
        colors.button_primary = hsla(palette.accent.fill);
        colors.button_primary_foreground = hsla(palette.accent.on_fill);
        colors.secondary = hsla(palette.raised);
        colors.secondary_foreground = hsla(palette.text);
        colors.button = hsla(palette.raised);
        colors.button_foreground = hsla(palette.text);
        colors.danger = hsla(palette.danger);
        colors.accent = hsla(palette.selection);
        colors.accent_foreground = hsla(palette.strong);
        colors.ring = hsla(palette.accent.fill);
        colors.selection = hsla(hexa(0x8d95a1, 0.3));
    });
    cx.refresh_windows();
}

/// Embedded icons, `icons/<name>.svg` from the Hugeicons free set, stroke rounded at 1.5 px (MIT,
/// see `assets/icons/LICENSE-HUGEICONS.md`).
pub struct Assets;

macro_rules! embedded {
    ($($name:literal),+ $(,)?) => {
        fn embedded(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("icons/", $name, ".svg") => {
                    Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")))
                })+
                _ => None,
            }
        }
    };
}

embedded!(
    "basket",
    "chevron-right",
    "home",
    "info",
    "link",
    "lock",
    "refresh",
    "volume"
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(embedded(path).map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// An icon's asset path.
pub fn icon_path(name: &str) -> SharedString {
    format!("icons/{name}.svg").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Rgba) -> f32 {
        let channel = |c: f32| {
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_meets_aa_in_both_modes_and_every_accent() {
        for mode in [Mode::Dark, Mode::Light] {
            for accent in AccentPreset::ALL {
                let p = Palette::new(mode, accent);
                let surfaces = [
                    p.frame,
                    p.canvas,
                    p.raised,
                    p.selection,
                    p.selection_quiet,
                    p.hover,
                ];
                for surface in surfaces {
                    for (name, ink) in [
                        ("text", p.text),
                        ("strong", p.strong),
                        ("figure", p.figure),
                        ("muted", p.muted),
                        ("danger", p.danger),
                    ] {
                        let ratio = contrast(ink, surface);
                        assert!(ratio >= 4.5, "{name} on {surface:?} in {mode:?}: {ratio}");
                    }
                }
                // Row sizes sit between the names and the muted labels.
                let on_canvas = |ink| contrast(ink, p.canvas);
                assert!(
                    on_canvas(p.muted) < on_canvas(p.figure)
                        && on_canvas(p.figure) < on_canvas(p.text),
                    "figure ink in {mode:?}"
                );
                // Bars are graphics: 3:1 against the rows they sit in.
                for surface in [p.canvas, p.selection] {
                    let ratio = contrast(p.accent.bar, surface);
                    assert!(ratio >= 3.0, "{accent:?} bar in {mode:?}: {ratio}");
                }
                let ratio = contrast(p.accent.on_fill, p.accent.fill);
                assert!(ratio >= 4.5, "{accent:?} label in {mode:?}: {ratio}");
                assert!(contrast(p.kbd_text, p.kbd) >= 4.5, "keys in {mode:?}");
                assert!(
                    contrast(hex(0xffffff), p.danger_fill) >= 4.5,
                    "danger in {mode:?}"
                );
            }
        }
    }
}
