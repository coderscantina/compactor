//! The basket of each scan window: Space marks rows, the panel on the right lists them, the
//! preview shows what Apply will do, and Apply moves them to the Trash or deletes them for good.
//! Nothing is removed by a single key, and Apply is the only code path that removes anything.
//!
//! For later milestones:
//!
//! - the lens marks entries through the [`LensMarker`] that [`attach`] registers, with
//!   [`MarkOrigin::Lens`], which defaults to a permanent delete. The panel is
//!   `ScanWindow::basket`;
//! - the helper routes the items the user can't remove with [`set_helper`]. Until one is set,
//!   the preview lists them as needing the helper and Apply skips them.

pub mod apply;
pub mod model;
mod notice;
mod panel;
mod parts;
mod preview;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use gpui::{
    App, AppContext, Entity, FocusHandle, Global, KeyBinding, ParentElement, Render, Styled,
    WeakEntity, Window, actions, px,
};
use gpui_component::{Root, WindowExt, dialog::DialogEntrance};

pub use apply::{Helper, HelperDelete};
pub use model::{Basket, Destination, Item, MarkOrigin, Marked};
pub use panel::BasketPanel;

use compactor_scan::{EntryId, Tree};

use crate::format;
use crate::reclaimable::LensMarker;
use crate::scan_window::ScanWindow;
use crate::theme;
use notice::Notice;
use preview::Preview;

actions!(
    basket,
    [Confirm, Cancel, TogglePermanent, OpenTrash, EmptyTrash]
);

/// The key context of the basket's dialogs.
const DIALOG: &str = "BasketDialog";

/// Binds the keys of the preview and the notices. Call once at startup.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Confirm, Some(DIALOG)),
        KeyBinding::new("escape", Cancel, Some(DIALOG)),
        KeyBinding::new("p", TogglePermanent, Some(DIALOG)),
        KeyBinding::new("t", OpenTrash, Some(DIALOG)),
        KeyBinding::new("e", EmptyTrash, Some(DIALOG)),
    ]);
}

/// Gives a new scan window its basket: the panel, the row marks, the lens's marks and the notice
/// on close.
pub fn attach(scan_window: &Entity<ScanWindow>, window: &mut Window, cx: &mut App) {
    let panel = cx.new(|cx| BasketPanel::new(scan_window, cx));
    scan_window.update(cx, |this, cx| {
        let decorated = panel.clone();
        this.add_decorator(
            move |entry, decoration, cx| decorated.read(cx).decorate(entry, decoration),
            cx,
        );
        this.set_lens_marker(Rc::new(LensMarks(panel.downgrade())), cx);
        this.set_basket(panel, cx);
    });
    window.on_window_should_close(cx, may_close);
}

/// The lenses mark into the panel. Items of the reclaimable lens default to a permanent delete.
struct LensMarks(WeakEntity<BasketPanel>);

impl LensMarker for LensMarks {
    fn mark(&self, tree: &Tree, id: EntryId, permanent: bool, cx: &mut App) {
        let origin = if permanent {
            MarkOrigin::Lens
        } else {
            MarkOrigin::User
        };
        if let Some(panel) = self.0.upgrade() {
            panel.update(cx, |panel, cx| panel.mark(tree, id, origin, cx));
        }
    }

    fn unmark(&self, path: &Path, cx: &mut App) {
        if let Some(panel) = self.0.upgrade() {
            panel.update(cx, |panel, cx| panel.unmark_path(path, cx));
        }
    }

    fn is_marked(&self, path: &Path, cx: &App) -> bool {
        self.0
            .upgrade()
            .is_some_and(|panel| panel.read(cx).basket().holds(path))
    }
}

struct HelperGlobal(Helper);

impl Global for HelperGlobal {}

/// Sends the items the user can't remove to `helper`, for milestone 08's root helper.
pub fn set_helper(helper: Helper, cx: &mut App) {
    cx.set_global(HelperGlobal(helper));
}

/// Lists the items the user can't remove as needing the helper again, after it was switched
/// off.
pub fn clear_helper(cx: &mut App) {
    if cx.has_global::<HelperGlobal>() {
        cx.remove_global::<HelperGlobal>();
    }
}

fn helper(cx: &App) -> Option<Helper> {
    cx.try_global::<HelperGlobal>()
        .map(|helper| helper.0.clone())
}

/// Opens the preview of a filled basket.
pub(crate) fn review(
    panel: Entity<BasketPanel>,
    scan_window: WeakEntity<ScanWindow>,
    window: &mut Window,
    cx: &mut App,
) {
    // Deferred, so neither the window nor the panel is in use while the preview reads them.
    window.defer(cx, move |window, cx| {
        if panel.read(cx).is_empty() || window.has_active_dialog(cx) {
            return;
        }
        let preview = cx.new(|cx| Preview::new(panel.clone(), scan_window, cx));
        panel.update(cx, |panel, _| panel.preview = Some(preview.downgrade()));
        open(preview, window, cx);
    });
}

/// A view shown in one of the basket's dialogs.
trait Dialogue: Render {
    fn focus(&self) -> &FocusHandle;
    /// Whether a click outside may close it.
    fn closable(&self) -> bool;
}

fn open<V: Dialogue>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    let first = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            let focus = view.read(cx).focus().clone();
            window.focus(&focus, cx);
        }
        dialog
            .w(px(480.))
            .close_button(false)
            .keyboard(false)
            .overlay_closable(view.read(cx).closable())
            .entrance(DialogEntrance::Fade)
            .bg(theme::palette(cx).float)
            .child(view.clone())
    });
}

/// Opens the Trash in Finder. A failure goes to stderr.
pub fn open_trash() {
    if let Err(error) = crate::fs_ops::open_trash() {
        eprintln!("compactor: open the Trash: {error}");
    }
}

/// The panel of the scan window in `window`.
fn panel_of(window: &Window, cx: &App) -> Option<Entity<BasketPanel>> {
    let root = window.root::<Root>().flatten()?;
    let view = root.read(cx).view().clone().downcast::<ScanWindow>().ok()?;
    view.read(cx).basket().cloned()
}

fn summary(panel: &BasketPanel) -> String {
    format!(
        "{}, {} marked",
        format::items(panel.len() as u64),
        format::size(panel.total())
    )
}

/// Closes the window unless its basket holds items; then the notice asks first.
pub(crate) fn may_close(window: &mut Window, cx: &mut App) -> bool {
    let Some(panel) = panel_of(window, cx).filter(|panel| !panel.read(cx).is_empty()) else {
        return true;
    };
    if !window.has_active_dialog(cx) {
        let line = summary(panel.read(cx));
        let notice = cx.new(|cx| {
            Notice::new(
                "Close with an unapplied basket?",
                line,
                "Closing discards the basket. Nothing is removed.".into(),
                "Discard and close",
                move |window, cx| {
                    panel.update(cx, |panel, cx| panel.clear(cx));
                    window.remove_window();
                },
                cx,
            )
        });
        open(notice, window, cx);
    }
    false
}

/// Quits, unless a window holds a filled basket; then the notice asks first in that window.
pub fn quit(cx: &mut App) {
    // Cmd+Q arrives inside the focused window's update, where that window can't be read.
    cx.defer(quit_now);
}

fn quit_now(cx: &mut App) {
    let filled: Vec<_> = cx
        .windows()
        .into_iter()
        .filter(|handle| {
            handle
                .update(cx, |_, window, cx| {
                    panel_of(window, cx).is_some_and(|panel| !panel.read(cx).is_empty())
                })
                .unwrap_or(false)
        })
        .collect();
    let Some(first) = filled.first() else {
        cx.quit();
        return;
    };
    let others = filled.len() - 1;
    let _ = first.update(cx, |_, window, cx| {
        window.activate_window();
        if window.has_active_dialog(cx) {
            return;
        }
        let Some(panel) = panel_of(window, cx) else {
            return;
        };
        let line = summary(panel.read(cx));
        let body = match others {
            0 => "Quitting discards the basket. Nothing is removed.".to_string(),
            1 => "Quitting discards it and the basket of 1 more window. Nothing is removed.".into(),
            n => format!(
                "Quitting discards it and the baskets of {n} more windows. Nothing is removed."
            ),
        };
        let notice = cx.new(|cx| {
            Notice::new(
                "Quit with an unapplied basket?",
                line,
                body,
                "Discard and quit",
                |_, cx| cx.quit(),
                cx,
            )
        });
        open(notice, window, cx);
    });
}
