//! Full Disk Access: whether the app has it and the settings pane that grants it.

use std::path::Path;

/// The Privacy & Security pane with the Full Disk Access list.
pub const SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

/// Whether the app may read files that Full Disk Access protects. The user's TCC database is
/// readable only with it, which is the usual test since macOS has no API that asks.
pub fn granted(home: &Path) -> bool {
    std::fs::File::open(home.join("Library/Application Support/com.apple.TCC/TCC.db")).is_ok()
}
