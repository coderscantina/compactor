//! The Compactor app: scan windows on gpui. `main.rs` parses the command line and calls [`run`].
//!
//! With `COMPACTOR_CONTROL=1` the app also takes requests on a socket, see [`control`].

pub mod actions;
pub mod basket;
pub mod control;
pub mod format;
pub mod fs_ops;
pub mod scan_window;
pub mod theme;
pub mod ui;

use std::path::PathBuf;

use gpui::{App, Menu, MenuItem, PathPromptOptions};

use actions::{ChooseFolder, CloseWindow, Quit, RescanAll, ShowPicker, ToggleSizeMode};

/// Runs the app with a scan window per folder, or the folder chooser when there is none.
pub fn run(folders: Vec<PathBuf>) {
    gpui_platform::application()
        .with_assets(theme::Assets)
        .run(move |cx| {
            theme::init(cx.window_appearance(), cx);
            actions::bind(cx);
            basket::init(cx);
            // Asks first when a basket holds items.
            cx.on_action(|_: &Quit, cx| basket::quit(cx));
            cx.on_action(|_: &ChooseFolder, cx| choose_folder(cx));
            // milestone 06: brings the picker back.
            cx.on_action(|_: &ShowPicker, _| {});
            cx.set_menus(menus());
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            if control::enabled() {
                control::listen(cx);
            }
            if folders.is_empty() {
                choose_folder(cx);
            }
            for folder in &folders {
                open(folder.clone(), cx);
            }
            if !control::enabled() {
                cx.activate(true);
            }
        });
}

fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Compactor").items([MenuItem::action("Quit Compactor", Quit)]),
        Menu::new("File").items([
            MenuItem::action("Choose Folder…", ChooseFolder),
            MenuItem::action("Rescan All", RescanAll),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        Menu::new("View").items([MenuItem::action(
            "Toggle Space on Disk and Logical Size",
            ToggleSizeMode,
        )]),
    ]
}

fn open(folder: PathBuf, cx: &mut App) {
    if let Err(error) = scan_window::open(&folder, cx) {
        eprintln!("compactor: {}: {error}", folder.display());
        if cx.windows().is_empty() {
            cx.quit();
        }
    }
}

/// Asks for a folder with the system chooser and scans it. Cancelling with no window open quits.
fn choose_folder(cx: &mut App) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Scan".into()),
    });
    cx.spawn(async move |cx| {
        let folder = chosen
            .await
            .ok()
            .and_then(Result::ok)
            .flatten()
            .and_then(|paths| paths.into_iter().next());
        cx.update(|cx| match folder {
            Some(folder) => open(folder, cx),
            None if cx.windows().is_empty() => cx.quit(),
            None => {}
        });
    })
    .detach();
}
