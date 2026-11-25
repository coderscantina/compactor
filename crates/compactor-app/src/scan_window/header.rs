//! The header in the transparent title bar: the target's name, the scan's progress and the
//! volume figures.

use compactor_scan::{SizeMode, Tree};
use gpui::{
    Div, FontWeight, Hsla, InteractiveElement, MouseButton, ParentElement, Pixels, Styled, div,
    prelude::FluentBuilder, px,
};

use super::{ScanWindow, target_name};
use crate::format;
use crate::theme::{HEADER_HEIGHT, Palette, TEXT_SM, TRAFFIC_LIGHTS};
use crate::ui;

const FIGURE_HEIGHT: Pixels = px(20.);

pub(super) fn render(this: &ScanWindow, tree: &Tree, palette: &Palette) -> Div {
    let muted: Hsla = palette.muted.into();
    let root = tree.entry(tree.root());
    let items = root.map_or(0, |root| root.items());
    let progress = if this.full_scan.is_some() {
        format!("Scanning, {} so far", format::items(items))
    } else if this.is_scanning() {
        format!("Rescanning, {}", format::items(items))
    } else {
        match this.finished {
            Some(elapsed) => format!("{} in {}", format::items(items), format::duration(elapsed)),
            None => format::items(items),
        }
    };
    let blocked = tree.blocked_count();

    div()
        .h(HEADER_HEIGHT)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.))
        .pl(TRAFFIC_LIGHTS)
        .pr(px(16.))
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
        .child(
            div()
                .flex_1()
                .min_w(px(340.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.strong)
                        .child(target_name(tree)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .text_size(TEXT_SM)
                        .text_color(muted)
                        .font_features(ui::tabular())
                        .child(div().flex_shrink_1().min_w_0().truncate().child(progress))
                        .when(blocked > 0, |line| {
                            let text = if blocked == 1 {
                                "1 folder blocked".to_string()
                            } else {
                                format!("{} folders blocked", format::count(blocked))
                            };
                            line.child(ui::note(Some("lock"), text, muted))
                        }),
                ),
        )
        .child(figures(this, tree, palette))
}

/// Space on the volume, or the folder's total and the volume's free space for a folder root.
fn figures(this: &ScanWindow, tree: &Tree, palette: &Palette) -> Div {
    let mode_label = match this.size_mode() {
        SizeMode::Disk => "on disk",
        SizeMode::Logical => "logical",
    };
    let total = tree.totals().get(this.size_mode());
    let mut pairs = Vec::new();
    match tree.volume() {
        Some(volume)
            if tree
                .path(tree.root())
                .is_some_and(|root| root == volume.mount_point) =>
        {
            pairs.push((format::size(volume.used), "used"));
            pairs.push((format::size(volume.free), "free"));
            if let Some(purgeable) = volume.purgeable {
                pairs.push((format::size(purgeable), "purgeable"));
            }
            pairs.push((format::size(volume.capacity), "capacity"));
        }
        Some(volume) => {
            pairs.push((format::size(total), mode_label));
            pairs.push((format::size(volume.free), "free"));
        }
        // The scanner reads the volume shortly after the scan starts. Until then the window
        // can't tell a volume from a folder, so it shows no figures rather than the wrong kind.
        None if this.full_scan.is_some() => {}
        None => pairs.push((format::size(total), mode_label)),
    }
    // Figures that don't fit wrap onto a hidden second line, so a narrow window drops them whole
    // from the end: capacity first, used last.
    div()
        .flex_shrink_1()
        .min_w_0()
        .h(FIGURE_HEIGHT)
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap_x(px(14.))
        .children(pairs.into_iter().map(|(value, label)| {
            div()
                .h(FIGURE_HEIGHT)
                .flex()
                .items_baseline()
                .gap(px(5.))
                .child(
                    ui::figure(value)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.strong),
                )
                .child(
                    div()
                        .text_size(TEXT_SM)
                        .text_color(palette.muted)
                        .whitespace_nowrap()
                        .child(label),
                )
        }))
}
