//! macOS calls for the selection: Quick Look, reveal in Finder, open in a terminal. Each takes a
//! path from the scan and must run on the main thread.

pub mod finder;
pub mod quick_look;
pub mod terminal;

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};

/// A file URL for `path`, built from its bytes, so names that aren't UTF-8 work too.
fn file_url(path: &Path) -> Option<Retained<AnyObject>> {
    let bytes = CString::new(path.as_os_str().as_bytes()).ok()?;
    let directory = Bool::new(path.is_dir());
    let base: Option<&AnyObject> = None;
    // SAFETY: a class method of NSURL with a NUL-terminated path; returns an autoreleased URL
    // or nil, which `Option<Retained>` retains.
    unsafe {
        msg_send![
            class!(NSURL),
            fileURLWithFileSystemRepresentation: bytes.as_ptr(),
            isDirectory: directory,
            relativeToURL: base
        ]
    }
}
