//! The scan window: a one-line title bar with the breadcrumb, size-sorted columns with the basket
//! panel on the right, and one strip under them, for one scan.
//!
//! [`ScanWindow`] is the one entity of the window. Later milestones call its public methods
//! instead of reaching into its parts:
//!
//! - the scan: [`ScanWindow::scan`], [`ScanWindow::scan_mut`], [`ScanWindow::rescan`] and
//!   [`ScanWindow::tree_changed`] after changing the tree, for example after a delete;
//! - the selection: [`ScanWindow::selected`], [`ScanWindow::selected_entry`],
//!   [`ScanWindow::selection_path`], [`ScanWindow::navigator`], [`ScanWindow::navigate_to`];
//! - sizes: [`ScanWindow::size_mode`], [`ScanWindow::set_size_mode`];
//! - rows: [`ScanWindow::add_decorator`] marks rows without editing the row element;
//! - the basket: [`ScanWindow::set_basket`] fills the panel slot on the right,
//!   [`ScanWindow::basket`] reads it, and [`ScanWindow::set_lens_marker`] lets the reclaimable
//!   lens mark into it;
//! - focus: [`ScanWindow::columns_focus`].
//!
//! The finding tools and the actions on the selection live in their own modules: the command
//! palette, find, go to path, the column filter and the commands, drawn over the window.
//!
//! Scan events arrive from the scanner's thread through a channel and only mark the window
//! dirty. The next frame applies them once, reading the tree for that frame only, and re-sorts
//! the columns at most twice a second while a scan runs.

mod basket_slot;
mod columns;
mod commands;
mod detail;
mod filter;
pub mod find;
mod footer;
pub mod goto;
mod header;
mod keys;
pub mod navigation;
mod overlay;
mod palette;
pub mod row;
pub mod widths;

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::root::{Dialogs, Root};
use compactor_scan::{Entry, EntryId, Event, JobId, Scan, ScanOptions, SizeMode, Sizes, Tree};
use gpui::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, Pixels, Render, ScrollHandle, ScrollStrategy, SharedString, Size, Styled,
    Subscription, Task, TitlebarOptions, UniformListScrollHandle, Window, WindowBounds,
    WindowOptions, div, point, prelude::FluentBuilder, px, size,
};

use crate::access_hint::{GrantFullDiskAccess, HideAccessHint};
use crate::actions::{self, *};
use crate::basket::OpenTrash;
use crate::platform::volumes::{self, MountedVolume};
use crate::reclaimable::{self, Reclaimable};
use crate::theme::{self, BASKET_WIDTH, ROW_HEIGHT, TITLE_BAR_HEIGHT};
use basket_slot::BasketSlot;
pub use navigation::{Navigator, Row};
pub use row::{Decoration, Decorator, Tag};

/// While a scan runs, a column is sorted again at most this often.
const RESORT_INTERVAL: Duration = Duration::from_millis(500);

/// Starts a scan of `path` and opens its window.
pub fn open(path: &Path, cx: &mut App) -> io::Result<()> {
    let (sender, events) = async_channel::unbounded();
    let reclaimable = Reclaimable::load();
    let options = ScanOptions {
        blocked_dirs: Some(crate::helper_client::dir_source()),
        rules: Some(reclaimable.rules()),
    };
    let (scan, job) = Scan::start(path, options, move |event| {
        // The window may already be closed; then nobody listens.
        let _ = sender.try_send(event);
    })?;
    let title = target_name(&scan.read());
    let bounds = Bounds::centered(None, size(px(1100.), px(700.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(720.), px(420.))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.clone()),
                appears_transparent: true,
                // Centred in the one-line title bar.
                traffic_light_position: Some(point(px(16.), (TITLE_BAR_HEIGHT - px(14.)) / 2.)),
            }),
            // An unfocused window otherwise drops to 30 fps while its scan streams in.
            inactive_frame_interval: None,
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| ScanWindow::new(scan, job, events, reclaimable, window, cx));
            crate::basket::attach(&view, window, cx);
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
    .map_err(|error| io::Error::other(error.to_string()))?;
    Ok(())
}

/// The root's name as the header and the window title show it: a volume's name as Finder shows
/// it, so `/` reads "Macintosh HD", otherwise the folder's name, or the path when it has none.
fn root_label(root: &Path, volumes: &[MountedVolume]) -> SharedString {
    if let Some(volume) = volumes.iter().find(|volume| volume.mount_point == root) {
        return volume.name.clone().into();
    }
    root.file_name()
        .map_or_else(
            || root.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
        .into()
}

fn target_name(tree: &Tree) -> SharedString {
    let root = tree.path(tree.root()).unwrap_or_default();
    root_label(&root, &volumes::mounted())
}

pub struct ScanWindow {
    scan: Scan,
    /// The root's name for the breadcrumb, read once: it asks the system for the volumes.
    root_name: SharedString,
    navigator: Navigator,
    /// Running jobs and what each rescans.
    jobs: HashMap<JobId, EntryId>,
    /// What each running subtree rescan's target measured before it started. Its row, its
    /// ancestors and the total keep showing that until the rescan has caught up, so no figure
    /// drops and climbs back.
    held: HashMap<JobId, Sizes>,
    /// The running full scan, of the root.
    full_scan: Option<JobId>,
    started: Instant,
    finished: Option<Duration>,
    /// Scan events arrived since the last frame.
    dirty: bool,
    /// Re-sort on the next frame, not waiting for the interval.
    resort_due: bool,
    last_sort: Instant,
    /// One scroll handle per column, keyed by the column's folder.
    lists: Vec<(EntryId, UniformListScrollHandle)>,
    columns_scroll: ScrollHandle,
    /// Column widths by position, for as long as the window lives.
    widths: widths::ColumnWidths,
    /// The column divider being dragged.
    drag: Option<columns::ColumnDrag>,
    /// The column count, focused column and window size the scroll positions were last set for.
    strip: Option<(usize, usize, Size<Pixels>)>,
    focus: FocusHandle,
    decorators: Vec<Decorator>,
    basket: BasketSlot,
    detail: detail::Detail,
    /// The keys card is open.
    keys_open: bool,
    /// The card's own focus while it is open, so no key reaches the rows behind it.
    keys_focus: FocusHandle,
    /// What had the keyboard before the card opened.
    keys_back: Option<FocusHandle>,
    keys_scroll: ScrollHandle,
    pub(crate) reclaimable: Reclaimable,
    /// The palette, find or go to path, when one is open.
    overlay: Option<overlay::Overlay>,
    /// The column filter's field while it is shown.
    filter: Option<filter::FilterField>,
    _events: Task<()>,
    _appearance: Subscription,
}

impl ScanWindow {
    fn new(
        scan: Scan,
        job: JobId,
        events: async_channel::Receiver<Event>,
        reclaimable: Reclaimable,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let navigator = Navigator::new(&scan.read(), crate::prefs::size_mode(cx));
        let root = scan.read().root();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let pump = cx.spawn(async move |this, cx| {
            while let Ok(first) = events.recv().await {
                let mut batch = vec![first];
                while let Ok(event) = events.try_recv() {
                    batch.push(event);
                }
                if this
                    .update(cx, |this, cx| this.on_events(&batch, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            theme::system_changed(window.appearance(), cx);
        });
        theme::system_changed(window.appearance(), cx);
        let root_name = target_name(&scan.read());
        let mut this = ScanWindow {
            scan,
            root_name,
            navigator,
            jobs: HashMap::from([(job, root)]),
            held: HashMap::new(),
            full_scan: Some(job),
            started: Instant::now(),
            finished: None,
            dirty: true,
            resort_due: true,
            last_sort: Instant::now(),
            lists: Vec::new(),
            columns_scroll: ScrollHandle::new(),
            widths: widths::ColumnWidths::from_saved(&crate::prefs::get(cx).column_widths),
            drag: None,
            strip: None,
            focus,
            decorators: vec![
                Rc::new(reclaimable::tag),
                Rc::new(crate::simulators::decorate),
            ],
            basket: BasketSlot::default(),
            detail: detail::Detail::default(),
            keys_open: false,
            keys_focus: cx.focus_handle(),
            keys_back: None,
            keys_scroll: ScrollHandle::new(),
            reclaimable,
            overlay: None,
            filter: None,
            _events: pump,
            _appearance: appearance,
        };
        this.sync_lists();
        this
    }

    pub fn scan(&self) -> &Scan {
        &self.scan
    }

    /// For changes to the tree outside a scan. Call [`ScanWindow::tree_changed`] afterwards.
    pub fn scan_mut(&mut self) -> &mut Scan {
        &mut self.scan
    }

    pub fn navigator(&self) -> &Navigator {
        &self.navigator
    }

    /// The selected row of the focused column.
    pub fn selected(&self) -> Option<Row> {
        self.navigator.selected()
    }

    /// The selected entry of the focused column, `None` on the "Not accounted for" row.
    pub fn selected_entry(&self) -> Option<EntryId> {
        self.navigator.selected_entry()
    }

    /// The selected row of every column, from the root column to the preview column.
    pub fn selection_path(&self) -> Vec<Option<Row>> {
        self.navigator.selection_path()
    }

    pub fn size_mode(&self) -> SizeMode {
        self.navigator.mode()
    }

    /// Whether a rescan of this entry runs.
    pub fn is_busy(&self, id: EntryId) -> bool {
        self.jobs.values().any(|target| *target == id)
    }

    /// What to add to the tree's size of `id` while rescans below it run: for each one, what its
    /// target measured before less what the rescan has counted so far.
    pub fn held_size(&self, tree: &Tree, id: EntryId, mode: SizeMode) -> u64 {
        self.held
            .iter()
            .filter_map(|(job, before)| {
                let target = *self.jobs.get(job)?;
                let counted = tree.entry(target)?.size(mode);
                let missing = before.get(mode).saturating_sub(counted);
                let mut at = Some(target);
                while let Some(here) = at {
                    if here == id {
                        return Some(missing);
                    }
                    at = tree.entry(here)?.parent();
                }
                None
            })
            .sum()
    }

    /// Whether a running rescan has `id` or a folder above it as its target.
    fn rescan_covers(&self, tree: &Tree, id: EntryId) -> bool {
        let mut at = Some(id);
        while let Some(here) = at {
            if self.is_busy(here) {
                return true;
            }
            at = tree.entry(here).and_then(|entry| entry.parent());
        }
        false
    }

    /// The folders above the targets of the running subtree rescans. Their columns keep their
    /// order, as their rows keep their figures, so a rescanned row doesn't sink and come back.
    fn held_dirs(&self, tree: &Tree) -> Vec<EntryId> {
        self.held
            .keys()
            .filter_map(|job| self.jobs.get(job))
            .flat_map(|target| {
                std::iter::successors(tree.entry(*target).and_then(|entry| entry.parent()), |id| {
                    tree.entry(*id).and_then(|entry| entry.parent())
                })
            })
            .collect()
    }

    /// Whether a subtree rescan runs, so figures that count it are behind.
    pub fn holds_sizes(&self) -> bool {
        !self.held.is_empty()
    }

    /// Whether a scan or rescan runs and this folder has nothing counted yet, so its size isn't
    /// known. An empty folder outside a rescan reads the same until the rescan ends.
    pub fn is_pending(&self, tree: &Tree, entry: Entry<'_>) -> bool {
        self.is_scanning()
            && entry.kind() == compactor_scan::Kind::Directory
            && entry.state() == compactor_scan::State::Ok
            && entry.sizes() == Sizes::default()
            && tree.children(entry.id()).next().is_none()
    }

    /// Whether any scan or rescan runs.
    pub fn is_scanning(&self) -> bool {
        !self.jobs.is_empty()
    }

    pub fn columns_focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn set_size_mode(&mut self, mode: SizeMode, cx: &mut Context<Self>) {
        if mode == self.navigator.mode() {
            return;
        }
        let shifts = self.navigator.set_mode(&self.scan.read(), mode);
        self.last_sort = Instant::now();
        self.sync_lists();
        self.apply_shifts(&shifts);
        cx.notify();
    }

    /// Opens the columns down to `id` and selects it. `false` when the entry is gone.
    pub fn navigate_to(&mut self, id: EntryId, cx: &mut Context<Self>) -> bool {
        let moved = self.navigator.navigate_to(&self.scan.read(), id);
        if moved {
            self.after_move(cx);
            // A jump opens columns the user didn't walk through; each shows its selected row.
            for (column, (_, list)) in self.navigator.columns().iter().zip(&self.lists) {
                if let Some(index) = column.selected_index() {
                    list.scroll_to_item(index, ScrollStrategy::Nearest);
                }
            }
        }
        moved
    }

    /// Re-reads the tree on the next frame and re-sorts every column, after a change made
    /// through [`ScanWindow::scan_mut`] such as removing entries after a delete or tagging rules.
    pub fn tree_changed(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.resort_due = true;
        self.detail = detail::Detail::default();
        self.reclaimable.invalidate_lens();
        cx.notify();
    }

    /// Rescans an entry: a folder's subtree, a file's own entry, or the root as a full scan.
    pub fn rescan(&mut self, id: EntryId, cx: &mut Context<Self>) {
        let (root, before) = {
            let tree = self.scan.read();
            let Some(entry) = tree.entry(id) else {
                return;
            };
            // A rescan that already covers this entry answers the request.
            if self.rescan_covers(&tree, id) {
                return;
            }
            let before = entry.sizes();
            self.navigator.hold_place(&tree);
            (tree.root(), before)
        };
        self.reclaimable.reload(&mut self.scan);
        let job = self.scan.rescan(id);
        self.jobs.insert(job, id);
        if id != root {
            self.held.insert(job, before);
        }
        if id == root {
            self.full_scan = Some(job);
            self.started = Instant::now();
            self.finished = None;
        }
        cx.notify();
    }

    /// Adds a decorator that marks rows. See [`Decorator`] for its limits.
    pub fn add_decorator(
        &mut self,
        decorator: impl Fn(Entry<'_>, &mut Decoration, &App) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.decorators.push(Rc::new(decorator));
        cx.notify();
    }

    /// Shows the basket panel in the slot on the right.
    pub fn set_basket(
        &mut self,
        panel: Entity<crate::basket::BasketPanel>,
        cx: &mut Context<Self>,
    ) {
        self.basket.set(panel);
        cx.notify();
    }

    /// The window's state in one line, for the control channel.
    pub fn describe(&self, cx: &App) -> String {
        let tree = self.scan.read();
        let selected = match self.navigator.selected() {
            Some(Row::Entry(id)) => tree
                .path(id)
                .map_or_else(String::new, |path| path.display().to_string()),
            Some(Row::NotAccountedFor) => "<not accounted for>".into(),
            None => String::new(),
        };
        let mode = match self.size_mode() {
            SizeMode::Disk => "disk",
            SizeMode::Logical => "logical",
        };
        let items = tree.entry(tree.root()).map_or(0, |root| root.items());
        drop(tree);
        format!(
            "columns={} widths={} scrolled={} active={} mode={mode} jobs={} items={items} keys={} \
             selected={selected}{}",
            self.navigator.columns().len(),
            self.describe_widths(),
            self.describe_scroll(),
            self.navigator.active(),
            self.jobs.len(),
            self.keys_open,
            self.describe_overlay(cx),
        )
    }

    fn on_events(&mut self, events: &[Event], cx: &mut Context<Self>) {
        for event in events {
            if let Event::Done { job, .. } = event {
                self.jobs.remove(job);
                self.held.remove(job);
                if self.full_scan == Some(*job) {
                    self.full_scan = None;
                    self.finished = Some(self.started.elapsed());
                }
                self.resort_due = true;
                self.reclaimable.invalidate_lens();
                // A rescanned file may have a new date.
                self.detail = detail::Detail::default();
            }
        }
        self.dirty = true;
        cx.notify();
    }

    /// Applies the scan changes since the last frame. Runs once per frame at most.
    fn catch_up(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let resort = self.resort_due || self.last_sort.elapsed() >= RESORT_INTERVAL;
        let shifts = {
            let tree = self.scan.read();
            self.navigator.keep_order(self.held_dirs(&tree));
            let shifts = self.navigator.refresh(&tree, resort);
            if self.jobs.is_empty() {
                self.navigator.release_place(&tree);
            }
            shifts
        };
        if resort {
            self.resort_due = false;
            self.last_sort = Instant::now();
        }
        self.sync_lists();
        self.apply_shifts(&shifts);
    }

    /// Gives every column a scroll handle, a fresh one when its folder changed.
    fn sync_lists(&mut self) {
        let columns = self.navigator.columns();
        self.lists.truncate(columns.len());
        for (index, column) in columns.iter().enumerate() {
            match self.lists.get_mut(index) {
                Some((dir, _)) if *dir == column.dir() => {}
                Some(slot) => *slot = (column.dir(), UniformListScrollHandle::new()),
                None => self
                    .lists
                    .push((column.dir(), UniformListScrollHandle::new())),
            }
        }
    }

    /// Scrolls the strip so the newest column ends at the right edge, but never past the
    /// focused column's left edge. Runs when the columns, the focus or the width changed, so a
    /// sideways scroll by the user stays until then.
    fn keep_columns_in_view(&mut self, window: &Window) {
        let layout = (
            self.navigator.columns().len(),
            self.navigator.active(),
            window.viewport_size(),
        );
        if self.strip == Some(layout) {
            return;
        }
        let resized = self.strip.is_some_and(|(_, _, size)| size != layout.2);
        self.strip = Some(layout);
        let (count, active, size) = layout;
        if resized {
            self.reveal_selection();
        }
        let width = size.width - BASKET_WIDTH;
        let overflow = (self.column_left(count) - width).max(px(0.));
        let x = overflow.min(self.column_left(active));
        self.columns_scroll.set_offset(point(-x, px(0.)));
    }

    /// Scrolls each column by as many rows as its selection moved in a re-sort, so the selected
    /// row stays where it was on screen.
    fn apply_shifts(&self, shifts: &[navigation::Shift]) {
        for shift in shifts {
            let Some((_, list)) = self.lists.get(shift.column) else {
                continue;
            };
            let scroll = list.0.borrow().base_handle.clone();
            let mut offset = scroll.offset();
            let rows = shift.to as f32 - shift.from as f32;
            offset.y = (offset.y - ROW_HEIGHT * rows).min(px(0.));
            scroll.set_offset(offset);
        }
    }

    /// Keeps the selection and the newest column in view after the user moved.
    fn after_move(&mut self, cx: &mut Context<Self>) {
        self.sync_lists();
        self.reveal_selection();
        cx.notify();
    }

    /// Scrolls the focused column so its selected row is in view.
    fn reveal_selection(&self) {
        let active = self.navigator.active();
        if let (Some((_, list)), Some(index)) = (
            self.lists.get(active),
            self.navigator.active_column().selected_index(),
        ) {
            list.scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    fn navigate(
        &mut self,
        cx: &mut Context<Self>,
        step: impl FnOnce(&mut Navigator, &Tree) -> bool,
    ) {
        let moved = {
            let tree = self.scan.read();
            step(&mut self.navigator, &tree)
        };
        if moved {
            self.after_move(cx);
        }
    }

    /// A click on a breadcrumb segment: selects that folder in its column and gives the columns
    /// the keyboard, closing the lens when it is open.
    fn go_to_segment(&mut self, id: EntryId, window: &mut Window, cx: &mut Context<Self>) {
        self.close_lens(window, cx);
        window.focus(&self.focus, cx);
        self.navigate_to(id, cx);
    }

    /// Selects a clicked row and focuses the columns.
    fn click(&mut self, column: usize, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.navigate(cx, |navigator, tree| navigator.select(tree, column, index));
        cx.notify();
    }

    fn move_up(&mut self, _: &MoveUp, _: &mut Window, cx: &mut Context<Self>) {
        self.navigate(cx, |navigator, tree| navigator.move_by(tree, -1));
    }

    fn move_down(&mut self, _: &MoveDown, _: &mut Window, cx: &mut Context<Self>) {
        self.navigate(cx, |navigator, tree| navigator.move_by(tree, 1));
    }

    fn open_folder(&mut self, _: &OpenFolder, _: &mut Window, cx: &mut Context<Self>) {
        self.navigate(cx, |navigator, tree| navigator.open(tree));
    }

    fn back_to_parent(&mut self, _: &BackToParent, _: &mut Window, cx: &mut Context<Self>) {
        self.navigate(cx, |navigator, _| navigator.back());
    }

    fn rescan_selected(&mut self, _: &RescanSelected, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_entry() {
            self.rescan(id, cx);
        }
    }

    fn rescan_all(&mut self, _: &RescanAll, _: &mut Window, cx: &mut Context<Self>) {
        let root = self.scan.read().root();
        self.rescan(root, cx);
    }

    fn toggle_size_mode(&mut self, _: &ToggleSizeMode, _: &mut Window, cx: &mut Context<Self>) {
        let mode = match self.size_mode() {
            SizeMode::Disk => SizeMode::Logical,
            SizeMode::Logical => SizeMode::Disk,
        };
        self.set_size_mode(mode, cx);
    }

    /// What the strip and the palette need to pick the actions that apply. Over the lens the
    /// selection is the lens's row, which Enter shows in the columns.
    fn footer_selection(&self, tree: &Tree, window: &Window, cx: &App) -> actions::Selection {
        let lens = self.lens_open();
        let entry = self.acting_entry();
        let panel = self.basket().map(|panel| panel.read(cx));
        let lens_focused = self
            .lens_focus()
            .is_some_and(|handle| handle.contains_focused(window, cx));
        let focus = if self.focus.is_focused(window) || lens_focused {
            Focus::Columns
        } else if panel.is_some_and(|panel| panel.is_focused(window)) {
            Focus::Basket
        } else {
            Focus::Other
        };
        actions::Selection {
            folder: entry.is_some_and(|id| {
                lens || navigation::opens(tree, id) && tree.children(id).next().is_some()
            }),
            nested: !lens && self.navigator.active() > 0,
            entry: entry.is_some(),
            markable: entry
                .zip(panel)
                .is_some_and(|(id, panel)| panel.basket().toggles(tree, id)),
            marked: entry
                .zip(panel)
                .is_some_and(|(id, panel)| panel.basket().is_marked(id)),
            basket: panel.is_some_and(|panel| !panel.is_empty()),
            access_hint: crate::access_hint::shows(self, cx),
            focus,
        }
    }
}

impl Render for ScanWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.catch_up();
        self.sync_lists();
        self.keep_columns_in_view(window);
        // The lens hides the columns, so keys sent to their focus would reach nothing.
        if self.focus.is_focused(window)
            && let Some(lens) = self.lens_focus()
        {
            window.focus(&lens.clone(), cx);
        }
        let palette = theme::palette(cx);
        // The lens picks its selection while it renders, which the header and the strip show.
        let lens = reclaimable::overlay(self, &palette, cx);
        detail::request(self, cx);
        self.quick_look_follow();
        let entity = cx.entity();
        let dialog = window.has_active_dialog(cx);
        let (header, summary, mut selection) = {
            let tree = self.scan.read();
            (
                header::render(self, &tree, &palette, entity.clone(), window),
                detail::render(self, &tree, &palette),
                self.footer_selection(&tree, window, cx),
            )
        };
        if dialog {
            selection.focus = Focus::Dialog;
        }
        let handles = if self.lens_open() {
            Vec::new()
        } else {
            columns::handles(self, window, &entity, &palette)
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.frame)
            .text_color(palette.text)
            .font_family(theme::SANS)
            .text_size(theme::TEXT_BASE)
            .relative()
            .key_context(WINDOW)
            .on_action(cx.listener(Self::toggle_size_mode))
            .on_action(cx.listener(Self::rescan_all))
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::review_basket))
            .on_action(cx.listener(Self::toggle_permanent))
            .on_action(cx.listener(Self::clear_basket))
            .on_action(|_: &OpenTrash, _, cx| crate::basket::open_trash(cx))
            .on_action(|_: &GrantFullDiskAccess, _, cx| crate::access_hint::grant(cx))
            .on_action(|_: &HideAccessHint, _, cx| crate::access_hint::hide(cx))
            .on_action(cx.listener(Self::toggle_lens))
            .on_action(cx.listener(Self::toggle_files))
            .on_action(cx.listener(Self::show_rules))
            .on_action(cx.listener(Self::open_rules_file))
            .on_action(cx.listener(Self::command_palette))
            .on_action(cx.listener(Self::show_keys))
            .on_action(cx.listener(Self::reset_column_widths))
            .on_action(cx.listener(Self::find_in_scan))
            .on_action(cx.listener(Self::go_to_path))
            .on_action(cx.listener(Self::quick_look))
            .on_action(cx.listener(Self::reveal_in_finder))
            .on_action(cx.listener(Self::open_in_terminal))
            .on_action(cx.listener(Self::copy_path))
            .on_action(cx.listener(Self::copy_column_summary))
            .on_action(cx.listener(Self::dismiss))
            .child(header)
            .children(crate::access_hint::render(self, &palette, cx))
            .children(crate::helper_client::offer(self, &palette, cx))
            .children(reclaimable::error_strip(self, &palette, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .flex()
                    .bg(palette.canvas)
                    .border_y_1()
                    .border_color(palette.hairline)
                    .children(lens)
                    .when(!self.lens_open(), |area| {
                        area.child(
                            // The filter bars sit over the columns, outside their key context.
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .child(
                                    columns::render(self, entity, &palette)
                                        .key_context(COLUMNS)
                                        .track_focus(&self.focus)
                                        .on_action(cx.listener(Self::move_up))
                                        .on_action(cx.listener(Self::move_down))
                                        .on_action(cx.listener(Self::open_folder))
                                        .on_action(cx.listener(Self::back_to_parent))
                                        .on_action(cx.listener(Self::rescan_selected))
                                        .on_action(cx.listener(Self::toggle_mark))
                                        .on_action(cx.listener(Self::focus_basket))
                                        .on_action(cx.listener(Self::filter_column))
                                        .on_action(cx.listener(Self::widen_column))
                                        .on_action(cx.listener(Self::narrow_column)),
                                )
                                .children(filter::render(self, &palette)),
                        )
                    })
                    .child(self.basket.render(&palette))
                    .children(handles),
            )
            .child(footer::render(summary, selection, &palette))
            .children(overlay::render(self, window, cx))
            .children(keys::render(self, window, cx))
            .children(columns::drag_layer(self, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(name: &str, mount_point: &str) -> MountedVolume {
        MountedVolume {
            name: name.into(),
            mount_point: mount_point.into(),
            capacity: 0,
            free: 0,
            internal: true,
        }
    }

    #[test]
    fn a_volume_root_is_labelled_with_the_volume_name() {
        let volumes = [
            volume("Macintosh HD", "/"),
            volume("Backup", "/Volumes/Backup"),
        ];
        assert_eq!(root_label(Path::new("/"), &volumes), "Macintosh HD");
        assert_eq!(root_label(Path::new("/Volumes/Backup"), &volumes), "Backup");
    }

    #[test]
    fn a_folder_root_keeps_its_own_name() {
        let volumes = [volume("Macintosh HD", "/")];
        assert_eq!(
            root_label(Path::new("/Users/me/Projects"), &volumes),
            "Projects"
        );
        assert_eq!(root_label(Path::new("/"), &[]), "/");
    }
}
