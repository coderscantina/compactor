//! What the app and the root helper share: the protocol of `docs/contracts/helper-protocol.md`,
//! the XPC calls, the code signing checks and the app's client. The helper binary in `main.rs`
//! adds the listener and the request handlers.

pub mod client;
pub mod protocol;
pub mod trust;
pub mod xpc;

use std::ffi::CStr;

/// The helper's launchd label and Mach service, the same in its plist.
pub const SERVICE: &CStr = c"com.coderscantina.compactor.helper";
/// The plist name `SMAppService.daemon(plistName:)` takes, in `Contents/Library/LaunchDaemons`.
pub const PLIST: &str = "com.coderscantina.compactor.helper.plist";
