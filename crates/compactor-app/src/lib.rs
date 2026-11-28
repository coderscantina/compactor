//! The Compactor app: the picker, scan windows and settings on gpui. `main.rs` parses the
//! command line and calls [`run`].
//!
//! Built with the `control` feature and run with `COMPACTOR_CONTROL=1`, the app also takes
//! requests on a socket, see `control`. Builds that ship leave the feature off.

pub mod about;
pub mod access_hint;
pub mod actions;
pub mod basket;
#[cfg(feature = "control")]
pub mod control;
pub mod deletion_log;
pub mod format;
pub mod fs_ops;
pub mod fuzzy;
pub mod helper_client;
pub mod material;
pub mod picker;
pub mod platform;
pub mod prefs;
pub mod reclaimable;
pub mod root;
pub mod scan_window;
pub mod settings;
pub mod simulators;
pub mod text_field;
pub mod theme;
pub mod ui;
pub mod update_check;

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::root::Root;
use gpui::{AnyWindowHandle, App, Entity, Menu, MenuItem, PathPromptOptions, PromptLevel};

use actions::{
    AboutCompactor, ChooseFolder, CloseWindow, OpenSettings, Quit, RescanAll, ShowDeletionLog,
    ShowPicker, ToggleSizeMode,
};
use scan_window::ScanWindow;

/// Runs the app with a scan window per folder, or the picker when there is none.
pub fn run(folders: Vec<PathBuf>) {
    gpui_platform::application()
        .with_assets(theme::Assets)
        .run(move |cx| {
            theme::init(cx.window_appearance(), cx);
            material::init(cx);
            prefs::init(cx);
            let (appearance, accent) = (prefs::get(cx).appearance, prefs::get(cx).accent);
            theme::set_appearance(appearance, cx);
            theme::set_accent(accent, cx);
            text_field::bind(cx);
            actions::bind(cx);
            picker::bind(cx);
            settings::bind(cx);
            about::bind(cx);
            basket::init(cx);
            helper_client::init(cx);
            update_check::start(cx);
            // Asks first when a basket holds items.
            cx.on_action(|_: &Quit, cx| basket::quit(cx));
            cx.on_action(|_: &ChooseFolder, cx| choose_folder(cx));
            cx.on_action(|_: &ShowPicker, cx| picker::show(cx));
            cx.on_action(|_: &OpenSettings, cx| settings::show(cx));
            cx.on_action(|_: &AboutCompactor, cx| about::show(cx));
            cx.on_action(|_: &ShowDeletionLog, cx| deletion_log::reveal(cx));
            cx.set_menus(menus());
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            #[cfg(feature = "control")]
            let controlled = control::enabled();
            #[cfg(not(feature = "control"))]
            let controlled = false;
            #[cfg(feature = "control")]
            if controlled {
                control::listen(cx);
            }
            if folders.is_empty() {
                picker::show(cx);
            }
            for folder in &folders {
                if let Err(error) = scan(folder, cx) {
                    eprintln!("compactor: {}: {error}", folder.display());
                }
            }
            if cx.windows().is_empty() {
                cx.quit();
            }
            if !controlled {
                cx.activate(true);
            }
        });
}

fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Compactor").items([
            MenuItem::action("About Compactor", AboutCompactor),
            MenuItem::separator(),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Quit Compactor", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("Show Picker", ShowPicker),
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

/// Scans the folder at `path` in a new window and records it as a recent folder. When a window
/// already scans that folder, it comes forward instead.
pub fn scan(path: &Path, cx: &mut App) -> io::Result<()> {
    let path = std::fs::canonicalize(path)?;
    if !path.is_dir() {
        return Err(io::Error::from(io::ErrorKind::NotADirectory));
    }
    let existing = cx.windows().into_iter().find(|handle| {
        view_of::<ScanWindow>(*handle, cx).is_some_and(|view| {
            let tree = view.read(cx).scan().read();
            tree.path(tree.root()).as_deref() == Some(path.as_path())
        })
    });
    match existing {
        Some(handle) => bring_forward(handle, cx),
        None => {
            scan_window::open(&path, cx)?;
            prefs::update(cx, |prefs| prefs.add_recent(path, SystemTime::now()));
        }
    }
    Ok(())
}

/// The view of type `V` at the root of a window, if the window shows one.
pub fn view_of<V: 'static>(handle: AnyWindowHandle, cx: &App) -> Option<Entity<V>> {
    let root = handle.downcast::<Root>()?.read(cx).ok()?;
    root.view().clone().downcast::<V>().ok()
}

/// The first window whose root view is a `V`.
pub fn find_window<V: 'static>(cx: &App) -> Option<AnyWindowHandle> {
    cx.windows()
        .into_iter()
        .find(|handle| view_of::<V>(*handle, cx).is_some())
}

/// Brings a window to the front and makes it key.
pub fn bring_forward(handle: AnyWindowHandle, cx: &mut App) {
    let _ = handle.update(cx, |_, window, _| window.activate_window());
}

/// Tells the user that something they asked for didn't happen, as an alert on the front window,
/// or on any window while another app is in front. Without a window it goes to stderr.
pub fn tell(message: &str, detail: &str, cx: &mut App) {
    tell_in(None, message, detail, cx);
}

/// [`tell`] on the window that asked, when it is still open.
pub fn tell_in(asked: Option<AnyWindowHandle>, message: &str, detail: &str, cx: &mut App) {
    let window = asked
        .filter(|asked| cx.windows().contains(asked))
        .or_else(|| cx.active_window())
        .or_else(|| cx.windows().into_iter().next());
    let shown = window.is_some_and(|handle| {
        handle
            .update(cx, |_, window, cx| {
                // One button, so the answer isn't needed.
                drop(window.prompt(PromptLevel::Warning, message, Some(detail), &["OK"], cx));
            })
            .is_ok()
    });
    if !shown {
        eprintln!("compactor: {message}: {detail}");
    }
}

/// Asks for a folder with the system chooser and scans it.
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
        cx.update(|cx| {
            if let Some(folder) = folder
                && let Err(error) = scan(&folder, cx)
            {
                tell(
                    &format!("{} can't be scanned", folder.display()),
                    &error.to_string(),
                    cx,
                );
            }
        });
    })
    .detach();
}
