//! Open in terminal: the terminal app at a folder, through `open -a`.

use std::path::Path;
use std::process::Command;

/// The terminal app to open folders in.
// replaced by prefs at integration
pub fn app() -> String {
    "Terminal".into()
}

/// Opens `app` at `folder`. `open` returns once the app has the request, so it is waited for off
/// the main thread; a failure goes to stderr.
pub fn open(app: &str, folder: &Path) {
    let mut command = Command::new("/usr/bin/open");
    command.arg("-a").arg(app).arg(folder);
    std::thread::spawn(move || match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("compactor: open in terminal failed ({status})"),
        Err(error) => eprintln!("compactor: open in terminal: {error}"),
    });
}
