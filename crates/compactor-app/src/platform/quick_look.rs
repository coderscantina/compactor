//! Quick Look through the system preview panel, `QLPreviewPanel`.
//!
//! The panel normally finds its data source through the key window's responder chain. gpui's
//! window doesn't take part in that, so the panel's data source is set directly. The panel is
//! ordered front without becoming key, so the window keeps the keyboard: Y toggles the panel and
//! moving the selection updates it, as in Finder.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};

// QLPreviewPanel lives in QuickLookUI, which the Quartz umbrella framework loads.
#[link(name = "Quartz", kind = "framework")]
unsafe extern "C" {}

define_class!(
    /// The panel's data source: one item, the file URL it was made for.
    #[unsafe(super(NSObject))]
    #[name = "CompactorPreviewItem"]
    #[ivars = Retained<AnyObject>]
    struct PreviewItem;

    impl PreviewItem {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn count(&self, _panel: *mut AnyObject) -> isize {
            1
        }

        #[unsafe(method(previewPanel:previewItemAtIndex:))]
        fn item(&self, _panel: *mut AnyObject, _index: isize) -> *mut AnyObject {
            Retained::as_ptr(self.ivars()).cast_mut()
        }
    }
);

impl PreviewItem {
    fn new(url: Retained<AnyObject>) -> Retained<PreviewItem> {
        let this = PreviewItem::alloc().set_ivars(url);
        // SAFETY: NSObject's init on a freshly allocated instance.
        unsafe { msg_send![super(this), init] }
    }
}

thread_local! {
    /// The panel holds its data source weakly, so the current one lives here.
    static SHOWN: RefCell<Option<(PathBuf, Retained<PreviewItem>)>> = const { RefCell::new(None) };
}

fn panel() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"QLPreviewPanel")?;
    // SAFETY: the shared panel is created on first use, on the main thread.
    unsafe { msg_send![class, sharedPreviewPanel] }
}

fn is_visible(panel: &AnyObject) -> bool {
    // SAFETY: NSWindow.isVisible is a plain getter.
    unsafe { msg_send![panel, isVisible] }
}

/// Runs `work` on the main queue once the current gpui event is handled. The panel loads its
/// preview in a nested event loop, and the gpui tasks that run in it abort when they find the
/// app still borrowed by the event that opened the panel.
fn later(work: impl FnOnce() + Send + 'static) {
    DispatchQueue::main().exec_async(work);
}

/// Shows `path` in the panel, or closes the panel when it already shows it.
pub fn toggle(path: &Path) {
    let path = path.to_owned();
    later(move || toggle_now(&path));
}

fn toggle_now(path: &Path) {
    let Some(panel) = panel() else {
        return;
    };
    let same = SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|(shown, _)| shown == path));
    if is_visible(&panel) && same {
        close();
        return;
    }
    show(&panel, path);
    // SAFETY: NSWindow.orderFront: with a nil sender, on the main thread.
    unsafe {
        let _: () = msg_send![&*panel, orderFront: None::<&AnyObject>];
    }
}

/// Whether the panel was opened and not closed through [`toggle`] or [`close`].
pub fn is_open() -> bool {
    SHOWN.with_borrow(Option::is_some)
}

/// Moves an open panel to `path` when the selection changed. Does nothing while it is closed.
pub fn follow(path: Option<&Path>) {
    let Some(path) = path else {
        return;
    };
    let path = path.to_owned();
    later(move || follow_now(&path));
}

fn follow_now(path: &Path) {
    let shown = SHOWN.with_borrow(|shown| shown.as_ref().map(|(shown, _)| shown == path));
    if shown != Some(false) {
        return;
    }
    if let Some(panel) = panel().filter(|panel| is_visible(panel)) {
        show(&panel, path);
    }
}

/// Closes the panel if it is open.
pub fn close() {
    if SHOWN.with_borrow(Option::is_none) {
        return;
    }
    if let Some(panel) = panel() {
        // SAFETY: NSWindow.orderOut: with a nil sender, on the main thread.
        unsafe {
            let _: () = msg_send![&*panel, orderOut: None::<&AnyObject>];
            let _: () = msg_send![&*panel, setDataSource: None::<&AnyObject>];
        }
    }
    SHOWN.set(None);
}

fn show(panel: &AnyObject, path: &Path) {
    let Some(url) = super::file_url(path) else {
        return;
    };
    let item = PreviewItem::new(url);
    // SAFETY: the data source is a live object kept in `SHOWN` for as long as it is set.
    unsafe {
        let _: () = msg_send![panel, setDataSource: &*item];
        let _: () = msg_send![panel, reloadData];
    }
    SHOWN.set(Some((path.to_owned(), item)));
}
