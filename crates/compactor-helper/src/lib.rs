//! What the app and the root helper share: the protocol of `docs/contracts/helper-protocol.md`,
//! the XPC calls, the code signing checks, the delete right and its prompt, the app's client
//! and the no-follow delete walk. The helper binary in `main.rs` adds the listener and the
//! request handlers.

pub mod auth;
pub mod client;
pub mod protocol;
pub mod trust;
pub mod walk;
pub mod xpc;

use std::ffi::CStr;

/// The helper's launchd label and Mach service, the same in its plist.
pub const SERVICE: &CStr = c"com.coderscantina.compactor.helper";
/// The plist name `SMAppService.daemon(plistName:)` takes, in `Contents/Library/LaunchDaemons`.
pub const PLIST: &str = "com.coderscantina.compactor.helper.plist";
