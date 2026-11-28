//! The one-line title bar: a breadcrumb from the scan root to the selection beside the window
//! buttons, and the scan's total and progress at the right end. A click on a segment selects
//! that folder in its column. A long path gives up its middle segments first. The breadcrumb's
//! tooltip is the selection's absolute path, which Cmd+C copies.
//!
//! The right end is laid out first and never moves when the breadcrumb changes length: the
//! breadcrumb gets what is left.

use crate::root::Tooltip;
use compactor_scan::{EntryId, SizeMode, Tree};
use gpui::{
    AnyElement, Div, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, SharedString, Stateful, StatefulInteractiveElement, Styled, TextRun,
    Window, div, font, prelude::FluentBuilder, px,
};

use super::{Row, ScanWindow};
use crate::format;
use crate::theme::{self, Palette, TEXT_BASE, TEXT_SM, TITLE_BAR_HEIGHT, TRAFFIC_LIGHTS};
use crate::ui;

/// Space between a segment and the slash after it.
const SEPARATOR_GAP: Pixels = px(6.);
/// Space between the breadcrumb and the status.
const GAP: Pixels = px(16.);
/// Space between the status's items: progress, blocked count and figures.
const STATUS_GAP: Pixels = px(12.);
/// Space between a figure and its label, and between the lock and its count.
const INNER_GAP: Pixels = px(4.);
const PADDING_RIGHT: Pixels = px(16.);

struct Segment {
    /// `None` for the "Not accounted for" row, which is not a folder to go to.
    id: Option<EntryId>,
    name: SharedString,
}

pub(super) fn render(
    this: &ScanWindow,
    tree: &Tree,
    palette: &Palette,
    entity: Entity<ScanWindow>,
    window: &mut Window,
) -> Div {
    let (status, status_width) = status(this, tree, palette, window);
    let budget = window.viewport_size().width - TRAFFIC_LIGHTS - PADDING_RIGHT - GAP - status_width;

    div()
        .h(TITLE_BAR_HEIGHT)
        .flex_none()
        .flex()
        .items_center()
        .gap(GAP)
        .pl(TRAFFIC_LIGHTS)
        .pr(PADDING_RIGHT)
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
        .child(
            breadcrumb(segments(this, tree), budget, palette, entity, window).when_some(
                this.acting_entry().and_then(|id| tree.path(id)),
                |crumb, path| {
                    let path: SharedString = path.display().to_string().into();
                    crumb.tooltip(move |_, cx| Tooltip::view(path.clone(), cx))
                },
            ),
        )
        .child(status)
}

/// The path from the scan root to the selection: the root's name, then every folder down to the
/// selected row.
fn segments(this: &ScanWindow, tree: &Tree) -> Vec<Segment> {
    let (leaf, synthetic) = match this.acting_entry() {
        Some(id) => (Some(id), false),
        None => (
            Some(this.navigator.active_column().dir()),
            this.selected() == Some(Row::NotAccountedFor),
        ),
    };
    let mut chain = Vec::new();
    let mut next = leaf;
    while let Some(id) = next {
        let Some(entry) = tree.entry(id) else { break };
        let name = if id == tree.root() {
            this.root_name.clone()
        } else {
            entry.name().to_string_lossy().into_owned().into()
        };
        chain.push(Segment { id: Some(id), name });
        next = entry.parent();
    }
    chain.reverse();
    if synthetic {
        chain.push(Segment {
            id: None,
            name: "Not accounted for".into(),
        });
    }
    chain
}

fn breadcrumb(
    segments: Vec<Segment>,
    budget: Pixels,
    palette: &Palette,
    entity: Entity<ScanWindow>,
    window: &mut Window,
) -> Stateful<Div> {
    let last = segments.len().saturating_sub(1);
    let slash = measure(window, "/", TEXT_BASE, FontWeight::NORMAL) + SEPARATOR_GAP * 2.;
    let widths: Vec<Pixels> = segments
        .iter()
        .enumerate()
        .map(|(index, segment)| {
            let weight = if index == last {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            };
            measure(window, &segment.name, TEXT_BASE, weight)
        })
        .collect();
    let ellipsis = measure(window, "…", TEXT_BASE, FontWeight::NORMAL) + slash;
    let full: Pixels = widths.iter().copied().sum::<Pixels>() + slash * last as f32;

    // Which segments show: all when they fit, otherwise the root, an ellipsis and as many
    // segments from the end as fit. The last one always shows and truncates when it must.
    let mut shown: Vec<usize> = (0..segments.len()).collect();
    let mut collapsed = false;
    if full > budget && segments.len() > 2 {
        let mut used = widths[0] + slash + ellipsis + widths[last];
        let mut tail = vec![last];
        for index in (1..last).rev() {
            if used + widths[index] + slash > budget {
                break;
            }
            used += widths[index] + slash;
            tail.push(index);
        }
        tail.reverse();
        shown = std::iter::once(0).chain(tail).collect();
        collapsed = shown.len() < segments.len();
    }

    let muted: Hsla = palette.muted.into();
    let separator = || {
        div()
            .flex_none()
            .px(SEPARATOR_GAP)
            .text_color(palette.faint)
            .child("/")
    };
    let mut items: Vec<AnyElement> = Vec::new();
    for (position, index) in shown.iter().copied().enumerate() {
        if position > 0 {
            items.push(separator().into_any_element());
        }
        if collapsed && position == 1 {
            items.push(
                div()
                    .flex_none()
                    .text_color(muted)
                    .child("…")
                    .into_any_element(),
            );
            items.push(separator().into_any_element());
        }
        let segment = &segments[index];
        let is_last = index == last;
        let hover: Hsla = palette.text.into();
        let mut element = div()
            .min_w_0()
            .truncate()
            .when(!is_last, |segment| segment.flex_none())
            .text_color(if is_last {
                palette.strong
            } else {
                palette.muted
            })
            .when(is_last, |segment| segment.font_weight(FontWeight::MEDIUM))
            .child(segment.name.clone());
        if let (Some(id), false) = (segment.id, is_last) {
            let entity = entity.clone();
            element = element
                .hover(move |segment| segment.text_color(hover))
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    // The title bar would start a window move otherwise.
                    cx.stop_propagation();
                    entity.update(cx, |this, cx| this.go_to_segment(id, window, cx));
                });
        }
        items.push(element.into_any_element());
    }

    div()
        .id("breadcrumb")
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .overflow_hidden()
        .whitespace_nowrap()
        .children(items)
}

/// The scan's state at the right end, small: progress while it runs, blocked folders when there
/// are any, then the total, labelled only in logical mode. A volume shows its used and free
/// space. Returns its measured width so the breadcrumb knows its room.
fn status(this: &ScanWindow, tree: &Tree, palette: &Palette, window: &mut Window) -> (Div, Pixels) {
    let root = tree.entry(tree.root());
    let items = root.map_or(0, |root| root.items());
    let progress = if this.full_scan.is_some() {
        Some(format!("Scanning, {}", format::items(items)))
    } else if this.is_scanning() {
        Some("Rescanning".to_string())
    } else {
        None
    };
    let blocked = tree.blocked_count();
    let blocked = (blocked > 0).then(|| format!("{} blocked", format::count(blocked)));
    // On disk is what the user expects; only the other mode needs a word.
    let mode_label = match this.size_mode() {
        SizeMode::Disk => "",
        SizeMode::Logical => "logical",
    };
    let total =
        tree.totals().get(this.size_mode()) + this.held_size(tree, tree.root(), this.size_mode());
    let figures: Vec<(String, &str)> = match tree.volume() {
        Some(volume)
            if tree
                .path(tree.root())
                .is_some_and(|root| root == volume.mount_point) =>
        {
            vec![
                (format::size(volume.used), "used"),
                (format::size(volume.free), "free"),
            ]
        }
        // Until the scanner read the volume the window can't tell a volume from a folder.
        None if this.full_scan.is_some() => Vec::new(),
        _ => vec![(format::size(total), mode_label)],
    };

    let mut width = px(0.);
    let mut parts = 0;
    let mut add = |part: Pixels| {
        width += part;
        parts += 1;
    };
    if let Some(progress) = &progress {
        add(measure(window, progress, TEXT_SM, FontWeight::NORMAL));
    }
    if let Some(blocked) = &blocked {
        add(theme::ICON_SM + INNER_GAP + measure(window, blocked, TEXT_SM, FontWeight::NORMAL));
    }
    for (value, label) in &figures {
        let label = if label.is_empty() {
            px(0.)
        } else {
            INNER_GAP + measure(window, label, TEXT_SM, FontWeight::NORMAL)
        };
        add(measure(window, value, TEXT_SM, FontWeight::MEDIUM) + label);
    }
    let width = width + STATUS_GAP * (parts.max(1) - 1) as f32;

    // Every item is one line of 13 px text, so centring their boxes puts the text on one baseline
    // and the lock on the text's centre line. `items_baseline` would not: gpui gives taffy no text
    // baselines, so a box's baseline is its first child's bottom edge, the lock's for the count.
    let muted: Hsla = palette.muted.into();
    let element = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(STATUS_GAP)
        .text_size(TEXT_SM)
        .text_color(muted)
        .font_features(ui::tabular())
        .whitespace_nowrap()
        .children(progress)
        .children(blocked.map(|text| ui::note(Some("lock"), text, muted).flex_shrink_0()))
        .children(figures.into_iter().map(|(value, label)| {
            div()
                .flex()
                .items_center()
                .gap(INNER_GAP)
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text)
                        .child(value),
                )
                .when(!label.is_empty(), |figure| figure.child(label))
        }));
    (element, width)
}

/// The width of one line of Geist text.
fn measure(window: &Window, text: &str, size: Pixels, weight: FontWeight) -> Pixels {
    let mut font = font(theme::SANS);
    font.weight = weight;
    let run = TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.to_string().into(), size, &[run], None)
        .width
}
