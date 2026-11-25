//! Elements the panel, the preview and the notices share.

use std::path::Path;

use gpui::{
    Div, ElementId, FontWeight, Hsla, InteractiveElement, ParentElement, Rgba, SharedString,
    Stateful, Styled, div, px,
};

use crate::theme::{self, Palette, TEXT_SM};
use crate::ui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The one action that commits: Review, Apply.
    Primary,
    /// The second confirm of a permanent delete.
    Danger,
    Quiet,
}

/// A button with the key that presses it, such as `Apply ↩`.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    keys: &'static str,
    tone: Tone,
    palette: &Palette,
) -> Stateful<Div> {
    let (fill, ink): (Rgba, Rgba) = match tone {
        Tone::Primary => (palette.accent.fill, palette.accent.on_fill),
        Tone::Danger => (palette.danger_fill, gpui::rgb(0xffffff)),
        Tone::Quiet => (palette.selection, palette.text),
    };
    let hover = Hsla::from(fill).opacity(0.88);
    div()
        .id(id)
        .h(px(32.))
        .px(px(12.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(theme::RADIUS)
        .bg(fill)
        .text_color(ink)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label.into())
        .child(key_glyphs(keys, Hsla::from(ink).opacity(0.72)))
}

/// Key glyphs in the color of the text around them, for buttons and switches.
pub fn key_glyphs(keys: &'static str, color: Hsla) -> Div {
    let family = if keys.is_ascii() {
        theme::SANS
    } else {
        ".SystemUIFont"
    };
    div()
        .font_family(family)
        .font_weight(FontWeight::NORMAL)
        .text_size(TEXT_SM)
        .text_color(color)
        .child(keys)
}

/// A label on the left, a size on the right in the strongest ink.
pub fn figure_line(label: impl Into<SharedString>, value: String, palette: &Palette) -> Div {
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(palette.muted)
                .child(label.into()),
        )
        .child(
            ui::figure(value)
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.strong),
        )
}

/// The item's name and the folder it is in, relative to the scan root's parent, such as
/// `rules/node` for `<root>/rules/node/node_modules`.
pub fn name_and_folder(path: &Path, root: &Path) -> (SharedString, SharedString) {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let base = root.parent().unwrap_or(root);
    let folder = path
        .parent()
        .map(|parent| match parent.strip_prefix(base) {
            // Only in a scan of `/`.
            Ok(relative) if relative.as_os_str().is_empty() => base.display().to_string(),
            Ok(relative) => relative.display().to_string(),
            Err(_) => parent.display().to_string(),
        })
        .unwrap_or_default();
    (name.into(), folder.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_read_from_the_scanned_folder_down() {
        let root = Path::new("/tmp/x/rules");
        assert_eq!(
            name_and_folder(Path::new("/tmp/x/rules/node/node_modules"), root),
            ("node_modules".into(), "rules/node".into())
        );
        assert_eq!(
            name_and_folder(Path::new("/tmp/x/rules/a"), root),
            ("a".into(), "rules".into())
        );
        assert_eq!(
            name_and_folder(Path::new("/a"), Path::new("/")),
            ("a".into(), "/".into())
        );
    }
}
