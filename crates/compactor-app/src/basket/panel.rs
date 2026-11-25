//! The basket panel in the fixed slot right of the columns: the marked items by size with their
//! folder and destination, the total and the Review button. B moves focus in and out. Empty, it
//! says how to mark and shows what the scan's reclaimable folders would free.

use std::collections::HashSet;
use std::ops::Range;
use std::path::PathBuf;

use compactor_scan::{Entry, EntryId, SizeMode, Sizes, Tree};
use gpui::{
    AnyElement, Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, ScrollStrategy, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, WeakEntity, Window, div, prelude::FluentBuilder, px, uniform_list,
};

use super::model::{Basket, Destination, MarkOrigin, Marked};
use super::parts::{self, Tone};
use super::preview::Preview;
use crate::actions::{BASKET, FocusBasket, MoveDown, MoveUp, ToggleMark};
use crate::format;
use crate::scan_window::{Decoration, ScanWindow};
use crate::theme::{self, BASKET_ROW_HEIGHT, Palette, TEXT_SM};
use crate::ui;

pub struct BasketPanel {
    basket: Basket,
    scan_window: WeakEntity<ScanWindow>,
    mode: SizeMode,
    root: PathBuf,
    /// Open column folders that are marked or inside a marked folder: their rows are covered.
    covered_dirs: HashSet<EntryId>,
    /// The scan's reclaimable total, for the empty basket.
    reclaimable: Sizes,
    focus: FocusHandle,
    selected: Option<PathBuf>,
    list: UniformListScrollHandle,
    /// The open preview, for the control channel.
    pub(super) preview: Option<WeakEntity<Preview>>,
    _observe: Subscription,
}

impl BasketPanel {
    pub(super) fn new(scan_window: &Entity<ScanWindow>, cx: &mut Context<Self>) -> Self {
        let root = {
            let tree = scan_window.read(cx).scan().read();
            tree.path(tree.root()).unwrap_or_default()
        };
        BasketPanel {
            basket: Basket::default(),
            scan_window: scan_window.downgrade(),
            mode: scan_window.read(cx).size_mode(),
            root,
            covered_dirs: HashSet::new(),
            reclaimable: Sizes::default(),
            focus: cx.focus_handle(),
            selected: None,
            list: UniformListScrollHandle::new(),
            preview: None,
            _observe: cx.observe(scan_window, |this, scan_window, cx| {
                this.sync(&scan_window, cx)
            }),
        }
    }

    pub fn basket(&self) -> &Basket {
        &self.basket
    }

    /// The basket's total in the window's size mode.
    pub fn total(&self) -> u64 {
        self.basket.total(self.mode)
    }

    pub fn len(&self) -> usize {
        self.basket.len()
    }

    pub fn is_empty(&self) -> bool {
        self.basket.is_empty()
    }

    pub fn size_mode(&self) -> SizeMode {
        self.mode
    }

    /// The scan root, which no item may be and every item is inside.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Marks an entry of the window's tree, as the lens does with [`MarkOrigin::Lens`]. Doesn't
    /// unmark an entry that is already marked.
    pub fn mark(
        &mut self,
        tree: &Tree,
        id: EntryId,
        origin: MarkOrigin,
        cx: &mut Context<Self>,
    ) -> Marked {
        let marked = self.basket.mark(tree, id, origin);
        self.changed(cx);
        marked
    }

    /// Space on a row: marks it or unmarks it.
    pub fn toggle(&mut self, tree: &Tree, id: EntryId, cx: &mut Context<Self>) -> Marked {
        let marked = self.basket.toggle(tree, id);
        self.changed(cx);
        marked
    }

    /// Takes a marked item out, as Space does in the panel.
    pub fn unmark_path(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if self.basket.unmark(path) {
            self.changed(cx);
        }
    }

    /// Whether the panel has the keyboard.
    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.basket.clear();
        self.changed(cx);
    }

    /// Switches every item between the Trash and delete for good.
    pub fn toggle_permanent(&mut self, cx: &mut Context<Self>) {
        let permanent = !self.basket.permanent();
        self.basket.set_permanent(permanent);
        cx.notify();
    }

    pub(super) fn basket_mut(&mut self) -> &mut Basket {
        &mut self.basket
    }

    /// Fills a row's decoration. Runs under the tree's read lock, see `Decorator`.
    pub(super) fn decorate(&self, entry: Entry<'_>, decoration: &mut Decoration) {
        if self.basket.is_empty() {
            return;
        }
        decoration.marked = self.basket.is_marked(entry.id());
        decoration.covered = entry
            .parent()
            .is_some_and(|parent| self.covered_dirs.contains(&parent));
    }

    /// After a change to the basket: sort, and recompute which rows are covered once the window
    /// is free to read.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        if let Some(scan_window) = self.scan_window.upgrade() {
            cx.defer(move |cx| scan_window.update(cx, |_, cx| cx.notify()));
        }
        cx.notify();
    }

    /// Catches up with the window: sizes, replaced entries, the size mode and the open columns.
    fn sync(&mut self, scan_window: &Entity<ScanWindow>, cx: &mut Context<Self>) {
        let window = scan_window.read(cx);
        let tree = window.scan().read();
        let mode = window.size_mode();
        let mut changed = self.basket.sync(&tree, mode, window.is_scanning()) || mode != self.mode;
        self.mode = mode;
        let covered: HashSet<EntryId> = if self.basket.is_empty() {
            HashSet::new()
        } else {
            window
                .navigator()
                .columns()
                .iter()
                .map(|column| column.dir())
                .filter(|dir| tree.path(*dir).is_some_and(|path| self.basket.holds(&path)))
                .collect()
        };
        if covered != self.covered_dirs {
            self.covered_dirs = covered;
            changed = true;
        }
        let reclaimable = tree.reclaimable_total();
        if reclaimable != self.reclaimable {
            self.reclaimable = reclaimable;
            changed = true;
        }
        drop(tree);
        if changed {
            cx.notify();
        }
    }

    fn selected_index(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.basket
            .items()
            .iter()
            .position(|item| &item.path == selected)
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        let items = self.basket.items();
        let Some(item) = items.get(index.min(items.len().saturating_sub(1))) else {
            self.selected = None;
            return;
        };
        self.selected = Some(item.path.clone());
        self.list.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn move_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        let index = match self.selected_index() {
            Some(index) => index.saturating_add_signed(delta),
            None => 0,
        };
        self.select(index, cx);
    }

    fn move_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        self.move_by(-1, cx);
    }

    fn move_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        self.move_by(1, cx);
    }

    /// Space or Backspace in the panel unmarks the selected item.
    fn unmark(&mut self, _: &ToggleMark, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.selected_index() else {
            return;
        };
        let path = self.basket.items()[index].path.clone();
        self.basket.unmark(&path);
        self.changed(cx);
        if self.basket.is_empty() {
            self.focus_columns(window, cx);
        } else {
            self.select(index, cx);
        }
    }

    /// Moves focus into the panel, onto the selected item or the largest.
    pub(crate) fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.basket.is_empty() {
            return;
        }
        if self.selected_index().is_none() {
            self.select(0, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn focus_columns(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(scan_window) = self.scan_window.upgrade() {
            let columns = scan_window.read(cx).columns_focus().clone();
            window.focus(&columns, cx);
        }
        cx.notify();
    }

    fn back_to_columns(&mut self, _: &FocusBasket, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_columns(window, cx);
    }

    fn review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        super::review(cx.entity(), self.scan_window.clone(), window, cx);
    }

    /// The basket in one line, for the control channel.
    pub fn describe(&self, cx: &gpui::App) -> String {
        let items = self
            .basket
            .items()
            .iter()
            .map(|item| {
                let destination = match self.basket.destination(item) {
                    Destination::Trash => "trash",
                    Destination::Permanent => "permanent",
                };
                format!(
                    "{}={}:{destination}",
                    item.path.display(),
                    item.sizes.get(self.mode)
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
        let stage = self
            .preview
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .map_or("closed", |preview| preview.read(cx).stage_name());
        format!(
            "count={} total={} permanent={} preview={stage} {items}",
            self.basket.len(),
            self.total(),
            self.basket.permanent(),
        )
    }

    fn rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let palette = theme::palette(cx);
        let focused = self.focus.is_focused(window);
        let selected = self.selected_index();
        range
            .filter_map(|index| {
                let item = self.basket.items().get(index)?;
                let (name, folder) = parts::name_and_folder(&item.path, &self.root);
                let destination = match self.basket.destination(item) {
                    Destination::Trash => "Trash",
                    Destination::Permanent => "Delete",
                };
                let background = (focused && selected == Some(index)).then_some(palette.selection);
                Some(
                    div()
                        .id(("basket-item", index))
                        .h(BASKET_ROW_HEIGHT)
                        .px(px(4.))
                        .child(
                            div()
                                .size_full()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap(px(2.))
                                .px(px(8.))
                                .rounded(theme::RADIUS)
                                .when_some(background, |row, color| row.bg(color))
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_color(if background.is_some() {
                                                    palette.strong
                                                } else {
                                                    palette.text
                                                })
                                                .child(name),
                                        )
                                        .child(
                                            ui::figure(format::size(item.sizes.get(self.mode)))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(palette.strong),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .text_size(TEXT_SM)
                                        .text_color(palette.muted)
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .overflow_hidden()
                                                .whitespace_nowrap()
                                                .text_ellipsis_start()
                                                .child(folder),
                                        )
                                        .child(div().flex_none().child(destination)),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select(index, cx);
                            window.focus(&this.focus, cx);
                        }))
                        .into_any_element(),
                )
            })
            .collect()
    }
}

impl Render for BasketPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let panel = div()
            .size_full()
            .flex()
            .flex_col()
            .key_context(BASKET)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::move_up))
            .on_action(cx.listener(Self::move_down))
            .on_action(cx.listener(Self::unmark))
            .on_action(cx.listener(Self::back_to_columns));
        if self.basket.is_empty() {
            return panel.child(empty(self.reclaimable.get(self.mode), &palette));
        }
        let count = format::items(self.basket.len() as u64);
        panel
            .child(
                header(&palette).child(
                    div()
                        .text_size(TEXT_SM)
                        .text_color(palette.muted)
                        .child(count),
                ),
            )
            .child(
                uniform_list("basket", self.basket.len(), cx.processor(Self::rows))
                    .track_scroll(&self.list)
                    .flex_1()
                    .min_h_0(),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .p(px(12.))
                    .border_t_1()
                    .border_color(palette.hairline)
                    .child(parts::figure_line(
                        "Total",
                        format::size(self.total()),
                        &palette,
                    ))
                    .child(
                        parts::button("review", "Review", "⌘↩", Tone::Primary, &palette)
                            .w_full()
                            .on_click(cx.listener(|this, _, window, cx| this.review(window, cx))),
                    ),
            )
    }
}

fn header(palette: &Palette) -> Div {
    div()
        .flex_none()
        .h(px(44.))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.strong)
                .child(ui::icon("basket", px(16.), palette.muted))
                .child("Basket"),
        )
}

/// The empty basket: what it is for, how to fill it, and what the reclaimable folders hold.
fn empty(reclaimable: u64, palette: &Palette) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(header(palette))
        .child(
            div()
                .px(px(12.))
                .text_size(TEXT_SM)
                .text_color(palette.muted)
                .child("Nothing marked. Mark a row with Space to collect it here. Nothing is removed until you apply the basket."),
        )
        .child(
            div()
                .mt(px(16.))
                .mx(px(12.))
                .pt(px(12.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .border_t_1()
                .border_color(palette.hairline)
                .child(parts::figure_line(
                    "Reclaimable",
                    format::size(reclaimable),
                    palette,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(TEXT_SM)
                        .text_color(palette.muted)
                        .child(ui::kbd("⌘L", palette))
                        .child("Reclaimable lens"),
                ),
        )
}
