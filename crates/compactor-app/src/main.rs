//! `compactor [folder...]` opens a scan window per folder. Without a folder, as when started
//! from Finder, it opens the picker. The app quits on Cmd+Q and when its last window closes.

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let folders: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    for folder in &folders {
        if !folder.is_dir() {
            eprintln!(
                "compactor: {} is not a folder\nusage: compactor [folder...]",
                folder.display()
            );
            return ExitCode::FAILURE;
        }
    }
    // Each scan's walkers keep a descriptor per open folder level, and launchd starts apps at
    // 256. Two windows scanning at once would run out and show readable folders as blocked.
    compactor_helper::walk::raise_fd_limit();
    compactor_app::run(folders);
    ExitCode::SUCCESS
}
