//! Open in terminal: the terminal app at a folder, through `open -a`.

use std::path::Path;
use std::process::Command;

/// Opens `app` at `folder`. `open` returns once the app has the request, so call it off the main
/// thread. `false` when the app didn't open, which mostly means no app has that name.
pub fn open(app: &str, folder: &Path) -> bool {
    Command::new("/usr/bin/open")
        .arg("-a")
        .arg(app)
        .arg(folder)
        .status()
        .is_ok_and(|status| status.success())
}
