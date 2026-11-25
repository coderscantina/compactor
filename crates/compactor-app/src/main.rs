//! `compactor [folder...]` opens a scan window per folder. Without a folder, as when started
//! from Finder, it asks for one with the system folder chooser until milestone 06 adds the
//! picker. The app quits on Cmd+Q and when its last window closes.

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
    compactor_app::run(folders);
    ExitCode::SUCCESS
}
