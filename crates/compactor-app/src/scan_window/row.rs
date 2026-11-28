//! One row of a column, one line high: mark gutter, type or state icon, name, quiet notes, the
//! size in a fixed cell, and the share of the parent as a rule along the row's bottom edge.
//!
//! Later milestones mark rows through [`Decoration`], filled by the decorators registered with
//! `ScanWindow::add_decorator`, instead of editing this element.

use std::rc::Rc;

use compactor_scan::{Entry, State};
use gpui::{
    App, Div, Hsla, InteractiveElement, IntoElement, ParentElement, Pixels, SharedString, Stateful,
    Styled, div, prelude::FluentBuilder, px, relative,
};

use crate::format;
use crate::material;
use crate::theme::{self, Palette, ROW_HEIGHT, SIZE_CELL_WIDTH};
use crate::ui;

/// How later milestones mark a row: in the basket, tagged by a rule.
#[derive(Clone, Default, Debug)]
pub struct Decoration {
    /// Marked for the basket. The only accent on a row besides its share rule.
    pub marked: bool,
    /// Inside a marked folder, so it can't be marked itself.
    pub covered: bool,
    /// Badges after the name, such as a reclaimable rule's name.
    pub tags: Vec<Tag>,
    /// A quiet note after the badges that names what the entry's own name doesn't, such as a
    /// simulator's device for its UUID folder. Unlike a state's note, the name gives way to it.
    pub note: Option<SharedString>,
}

#[derive(Clone, Debug)]
pub struct Tag {
    pub label: SharedString,
}

/// Fills a row's decoration. Called for visible rows only, every frame, with the tree's read lock
/// held: it must be quick and must not call `Scan::read` itself.
pub type Decorator = Rc<dyn Fn(Entry<'_>, &mut Decoration, &App)>;

/// What a row shows, read from the tree for one frame.
pub struct RowData {
    pub name: SharedString,
    /// The size in the window's size mode.
    pub size: u64,
    /// The share of the parent folder, 0 to 1.
    pub share: f32,
    /// A folder the running scan hasn't read yet. Its size shows as a dash, not as 0 bytes.
    pub pending: bool,
    pub state: State,
    /// A folder that opens in the next column.
    pub opens: bool,
    /// A rescan of this entry runs.
    pub busy: bool,
    pub selected: bool,
    /// The row's column has keyboard focus.
    pub focused: bool,
    /// The "Not accounted for" row.
    pub synthetic: bool,
    pub decoration: Decoration,
}

/// Rows under this share of their parent show no rule.
const MIN_SHARE: f32 = 0.01;
/// The row's inset in its column, on each side.
const INSET: Pixels = px(4.);
/// Padding inside the row's rounded box, on each side.
const PADDING: Pixels = px(4.);
const GUTTER: Pixels = px(8.);
const GAP: Pixels = px(6.);

/// Everything in a row besides the name, with the column's hairline: what a column needs around
/// its longest name to show it whole. Two insets, two paddings, the gutter, three gaps, the icon,
/// the size cell and the hairline; keep it in step with the constants above.
pub const CHROME: Pixels = px(2. * 4. + 2. * 4. + 8. + 3. * 6. + 16. + 76. + 1.);

/// The room a badge needs after the name to show its box and a few letters, its gap included.
/// With less the row leaves its badges out.
pub const BADGE_ROOM: Pixels = px(40.);

/// One line: mark gutter, the Material icon of the file or folder or a state's icon, the name and its quiet notes, then the size in
/// a fixed cell. The share of the parent is a 2 px rule along the bottom edge.
pub fn render(id: (&'static str, usize), row: RowData, palette: &Palette) -> Stateful<Div> {
    let muted: Hsla = palette.muted.into();
    let faint: Hsla = palette.faint.into();
    let name_color: Hsla = if row.synthetic {
        muted
    } else if row.selected && row.focused {
        palette.strong.into()
    } else {
        palette.text.into()
    };
    // The leading slot shows the file's or folder's type in the theme's colors. A state's quiet
    // icon wins over the type.
    let (state_icon, note): (Option<&str>, Option<&str>) = if row.busy {
        (Some("refresh"), Some("Rescanning"))
    } else {
        match row.state {
            State::Blocked => (Some("lock"), Some("No access")),
            State::Linked => (Some("link"), Some("Linked")),
            State::Cloned => (Some("link"), Some("Cloned")),
            State::OtherVolume => (Some("volume"), Some("Other volume")),
            State::Ok => (None, None),
        }
    };
    let icon = match state_icon {
        Some(name) => Some(ui::icon(name, theme::ICON_SM, muted).into_any_element()),
        None if row.synthetic => None,
        None => material::entry(&row.name, row.opens)
            .render(palette)
            .map(IntoElement::into_any_element),
    };
    let shared = matches!(row.state, State::Linked | State::Cloned);
    let sized = (row.state == State::Ok || shared) && !row.pending;
    let size = if sized {
        let size = ui::row_size(format::size(row.size), row.selected && row.focused, palette);
        if row.busy || row.synthetic || shared {
            size.text_color(muted)
        } else {
            size
        }
    } else {
        ui::row_size("–", false, palette).text_color(faint)
    };
    let bar = if row.synthetic {
        palette.faint
    } else {
        palette.accent.bar
    };
    let background = match (row.selected, row.focused) {
        (true, true) => Some(palette.selection),
        (true, false) => Some(palette.selection_quiet),
        _ => None,
    };

    div().id(id).h(ROW_HEIGHT).px(INSET).child(
        div()
            .size_full()
            .relative()
            .flex()
            .items_center()
            .gap(GAP)
            .px(PADDING)
            .rounded(theme::RADIUS)
            .when_some(background, |row, color| row.bg(color))
            .when(background.is_none(), |row| {
                row.hover(|style| style.bg(palette.hover))
            })
            .child(mark(&row.decoration, palette))
            .child(
                div()
                    .w(material::SIZE)
                    .flex_none()
                    .flex()
                    .justify_center()
                    .children(icon),
            )
            .child(
                div()
                    .min_w(px(24.))
                    .truncate()
                    .text_color(name_color)
                    .child(row.name),
            )
            .children(
                row.decoration
                    .tags
                    .into_iter()
                    .map(|tag| ui::badge(tag.label, palette)),
            )
            .children(row.decoration.note.map(|text| {
                // Shrinks at a quarter of the name's rate, so the name gives way first.
                div()
                    .flex_shrink(0.25)
                    .min_w_0()
                    .truncate()
                    .text_size(theme::TEXT_SM)
                    .text_color(muted)
                    .child(text)
            }))
            .children(note.map(|text| ui::note(None, text, muted)))
            .child(div().flex_1().min_w_0())
            .child(
                div()
                    .w(SIZE_CELL_WIDTH)
                    .flex_none()
                    .flex()
                    .justify_end()
                    .child(size),
            )
            // The share: a rule along the row's bottom edge, from the icon to the size's end.
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left(PADDING + GUTTER + GAP)
                    .right(PADDING)
                    .h(px(2.))
                    .child(
                        div()
                            .h_full()
                            .rounded(px(1.))
                            .when(row.share >= MIN_SHARE, |fill| {
                                fill.w(relative(row.share.min(1.0))).bg(bar)
                            }),
                    ),
            ),
    )
}

/// The gutter left of the name: an accent dot on a marked row, an accent ring on a row inside a
/// marked folder, empty space otherwise.
fn mark(decoration: &Decoration, palette: &Palette) -> Div {
    div()
        .w(GUTTER)
        .flex_none()
        .flex()
        .justify_center()
        .when(decoration.marked, |gutter| {
            gutter.child(div().size(px(6.)).rounded_full().bg(palette.accent.fill))
        })
        .when(decoration.covered && !decoration.marked, |gutter| {
            gutter.child(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .border_1()
                    .border_color(palette.accent.fill),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chrome_matches_the_row_layout() {
        let hairline = px(1.);
        assert_eq!(
            CHROME,
            INSET * 2.
                + PADDING * 2.
                + GUTTER
                + GAP * 3.
                + material::SIZE
                + SIZE_CELL_WIDTH
                + hairline
        );
    }
}
