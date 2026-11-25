//! Reveal in Finder: a Finder window on the item's folder with the item selected.

use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

pub fn reveal(path: &Path) {
    let Some(url) = super::file_url(path) else {
        return;
    };
    // SAFETY: NSWorkspace and NSArray class methods on the main thread with a live NSURL.
    unsafe {
        let workspace: Retained<AnyObject> = msg_send![class!(NSWorkspace), sharedWorkspace];
        let urls: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*url];
        let _: () = msg_send![&*workspace, activateFileViewerSelectingURLs: &*urls];
    }
}
