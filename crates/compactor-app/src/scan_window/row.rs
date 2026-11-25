//! One row of a column: mark gutter, name, quiet notes, size and the share bar.
//!
//! Later milestones mark rows through [`Decoration`], filled by the decorators registered with
//! `ScanWindow::add_decorator`, instead of editing this element.

use std::rc::Rc;

use compactor_scan::{Entry, State};
use gpui::{
    App, Div, FontWeight, Hsla, InteractiveElement, ParentElement, SharedString, Stateful, Styled,
    div, prelude::FluentBuilder, px, relative,
};

use crate::format;
use crate::theme::{self, Palette, ROW_HEIGHT};
use crate::ui;

/// How later milestones mark a row: in the basket, tagged by a rule.
#[derive(Clone, Default, Debug)]
pub struct Decoration {
    /// Marked for the basket. The only accent on a row besides its bar.
    pub marked: bool,
    /// Inside a marked folder, so it can't be marked itself.
    pub covered: bool,
    /// Quiet tags after the name, such as a reclaimable rule's name.
    pub tags: Vec<Tag>,
}

#[derive(Clone, Debug)]
pub struct Tag {
    /// An icon name from `theme::Assets`.
    pub icon: Option<&'static str>,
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

/// Rows under this share of their parent show no bar.
const MIN_SHARE: f32 = 0.01;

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
    let note = if row.busy {
        Some(ui::note(Some("refresh"), "Rescanning", muted))
    } else {
        match row.state {
            State::Blocked => Some(ui::note(Some("lock"), "No access", muted)),
            State::Linked => Some(ui::note(Some("link"), "Linked", muted)),
            State::OtherVolume => Some(ui::note(Some("volume"), "Other volume", muted)),
            State::Ok => None,
        }
    };
    let sized = matches!(row.state, State::Ok | State::Linked);
    let size = if sized {
        ui::figure(format::size(row.size))
            .text_color(if row.busy || row.synthetic || row.state == State::Linked {
                muted
            } else {
                palette.strong.into()
            })
            .font_weight(FontWeight::MEDIUM)
    } else {
        ui::figure("–").text_color(faint)
    };
    let bar: Hsla = if row.synthetic {
        palette.faint.into()
    } else {
        palette.accent.bar.into()
    };
    let background = match (row.selected, row.focused) {
        (true, true) => Some(palette.selection),
        (true, false) => Some(palette.selection_quiet),
        _ => None,
    };

    div().id(id).h(ROW_HEIGHT).px(px(4.)).child(
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(3.))
            .pl(px(4.))
            .pr(px(8.))
            .rounded(theme::RADIUS)
            .when_some(background, |row, color| row.bg(color))
            .when(background.is_none(), |row| {
                row.hover(|style| style.bg(palette.hover))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(mark(&row.decoration, palette))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(64.))
                            .truncate()
                            .text_color(name_color)
                            .child(row.name),
                    )
                    .children(note)
                    .children(
                        row.decoration
                            .tags
                            .into_iter()
                            .map(|tag| ui::note(tag.icon, tag.label, muted)),
                    )
                    .child(size)
                    .child(div().w(theme::ICON_SM).flex_none().when(row.opens, |slot| {
                        slot.child(ui::icon("chevron-right", theme::ICON_SM, faint))
                    })),
            )
            .child(
                div().h(px(3.)).ml(px(14.)).mr(px(20.)).child(
                    div()
                        .h_full()
                        .rounded(px(1.5))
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
        .w(px(8.))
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
