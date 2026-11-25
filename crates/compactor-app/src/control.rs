//! A debug control channel for agents and the keyboard walk: with `COMPACTOR_CONTROL=1` the app
//! listens on the Unix socket `$TMPDIR/compactor-<pid>.sock` (user only, removed on quit) and
//! doesn't bring itself to the front. Each request is one line of words, answered by one line
//! that starts with `ok` or `error`:
//!
//! - `windows`: `ok` and one `<id>:<title>` per window.
//! - `keys <id> <keystroke>...`: presses each keystroke in that window, such as `j`, `right`,
//!   `cmd-i` or `cmd-shift-r`.
//! - `type <id> <text>`: types the rest of the line into the window, one keystroke per
//!   character, as into a focused text field.
//! - `size <id> <width> <height>`: resizes the window's content.
//! - `appearance system|dark|light`: overrides the system appearance for the theme.
//! - `state <id>`: the scan window's columns, focus, size mode, running jobs and selection, and
//!   the open overlay with its text and results, the column filter and find's latency.
//! - `screenshot <id> <path.png>`: saves the window as a PNG with `screencapture`.
//!
//! Nothing here deletes or changes files; the scan window has no delete path.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use gpui::{AnyWindowHandle, App, AppContext, Keystroke, Modifiers, Window, px, size};
use gpui_component::Root;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::scan_window::ScanWindow;
use crate::theme::{self, Appearance};

/// How often the main thread picks up requests.
const POLL: Duration = Duration::from_millis(15);

type Reply = Result<String, String>;

struct Job {
    words: Vec<String>,
    reply: Sender<Reply>,
}

/// Whether the environment asks for the control channel.
pub fn enabled() -> bool {
    std::env::var_os("COMPACTOR_CONTROL").is_some_and(|value| value == "1")
}

/// Listens until the app quits. Prints the socket path, or why it could not open.
pub fn listen(cx: &mut App) {
    let path = std::env::temp_dir().join(format!("compactor-{}.sock", std::process::id()));
    let listener = match bind(&path) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("control channel {}: {error}", path.display());
            return;
        }
    };
    eprintln!("control channel on {}", path.display());
    cx.on_app_quit(move |_| {
        let _ = std::fs::remove_file(&path);
        async {}
    })
    .detach();

    let (jobs, inbox) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let jobs = jobs.clone();
            std::thread::spawn(move || serve(stream, jobs));
        }
    });
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            cx.update(|cx| drain(&inbox, cx));
        }
    })
    .detach();
}

fn bind(path: &Path) -> std::io::Result<UnixListener> {
    // A file left by an earlier run with the same pid is stale.
    let _ = std::fs::remove_file(path);
    let listener = UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

fn serve(stream: UnixStream, jobs: Sender<Job>) {
    let Ok(mut out) = stream.try_clone() else {
        return;
    };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else {
            return;
        };
        let words = line.split_whitespace().map(str::to_owned).collect();
        let (reply, answer) = mpsc::channel();
        if jobs.send(Job { words, reply }).is_err() {
            return;
        }
        let line = match answer.recv() {
            Ok(Ok(text)) if text.is_empty() => "ok".to_string(),
            Ok(Ok(text)) => format!("ok {text}"),
            Ok(Err(error)) => format!("error {error}"),
            Err(_) => return,
        };
        if writeln!(out, "{line}").is_err() {
            return;
        }
    }
}

fn drain(inbox: &Receiver<Job>, cx: &mut App) {
    while let Ok(job) = inbox.try_recv() {
        handle(job, cx);
    }
}

fn handle(Job { words, reply }: Job, cx: &mut App) {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let answer = match words.as_slice() {
        ["windows"] => Ok(windows(cx)),
        ["keys", id, keys @ ..] => {
            in_window(id, cx, |window, cx| press(keys, window, cx)).and_then(|pressed| pressed)
        }
        ["type", id, words @ ..] => {
            let text = words.join(" ");
            in_window(id, cx, |window, cx| type_text(&text, window, cx))
        }
        ["size", id, width, height] => match (width.parse::<f32>(), height.parse::<f32>()) {
            (Ok(width), Ok(height)) => in_window(id, cx, |window, _| {
                window.resize(size(px(width), px(height)));
                String::new()
            }),
            _ => Err("size takes a width and a height".into()),
        },
        ["appearance", name] => appearance(name).map(|appearance| {
            theme::set_appearance(appearance, cx);
            String::new()
        }),
        ["state", id] => in_window(id, cx, state).and_then(|state| state),
        ["screenshot", id, path] => {
            let path = PathBuf::from(path);
            match in_window(id, cx, |window, _| native_window(window)) {
                Ok(Some((number, view))) => {
                    cx.spawn(async move |cx| {
                        // A window behind others draws no frames, so it draws one now, outside
                        // the app's update, as AppKit asks for it.
                        // SAFETY: the view is gpui's live NSView, on the main thread.
                        unsafe {
                            let layer: *mut AnyObject = msg_send![&*view, layer];
                            if !layer.is_null() {
                                let _: () = msg_send![layer, setNeedsDisplay];
                                let _: () = msg_send![layer, displayIfNeeded];
                            }
                        }
                        let captured = cx.background_spawn(async move {
                            std::thread::sleep(Duration::from_millis(150));
                            capture(number, &path)
                        });
                        let _ = reply.send(captured.await);
                    })
                    .detach();
                    return;
                }
                Ok(None) => Err("the window has no native window".into()),
                Err(error) => Err(error),
            }
        }
        _ => Err(format!("unknown request: {}", words.join(" "))),
    };
    let _ = reply.send(answer);
}

fn appearance(name: &str) -> Result<Appearance, String> {
    match name {
        "system" => Ok(Appearance::System),
        "dark" => Ok(Appearance::Dark),
        "light" => Ok(Appearance::Light),
        _ => Err(format!("no appearance {name}")),
    }
}

fn windows(cx: &mut App) -> String {
    cx.windows()
        .into_iter()
        .filter_map(|handle| {
            handle
                .update(cx, |_, window, _| {
                    format!("{}:{}", handle.window_id().as_u64(), window.window_title())
                })
                .ok()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn press(keys: &[&str], window: &mut Window, cx: &mut App) -> Reply {
    for keys in keys {
        window.dispatch_keystroke(keystroke(keys)?, cx);
    }
    Ok(String::new())
}

/// Types `text` one character at a time. The request's words come joined by single spaces.
fn type_text(text: &str, window: &mut Window, cx: &mut App) -> String {
    for character in text.chars() {
        let key = character.to_string();
        window.dispatch_keystroke(
            Keystroke {
                key: if character == ' ' {
                    "space".into()
                } else {
                    key.to_lowercase()
                },
                key_char: Some(key),
                modifiers: Modifiers {
                    shift: character.is_uppercase(),
                    ..Modifiers::default()
                },
            },
            cx,
        );
    }
    String::new()
}

/// Parses `cmd-shift-r`, `space` or `j` the way the key map writes them.
fn keystroke(text: &str) -> Result<Keystroke, String> {
    let mut parts: Vec<&str> = text.split('-').collect();
    let key = match parts.pop() {
        // `cmd--` ends in an empty part for the minus key.
        Some("") => "-",
        Some(key) => key,
        None => return Err(format!("{text} is not a keystroke")),
    };
    let mut modifiers = Modifiers::default();
    for part in parts.iter().filter(|part| !part.is_empty()) {
        match *part {
            "cmd" => modifiers.platform = true,
            "shift" => modifiers.shift = true,
            "alt" => modifiers.alt = true,
            "ctrl" => modifiers.control = true,
            other => return Err(format!("{other} is not a modifier")),
        }
    }
    let typed = match key {
        "space" => Some(" ".to_string()),
        key if key.chars().count() == 1 => Some(key.to_string()),
        _ => None,
    };
    Ok(Keystroke {
        key_char: typed.filter(|_| !modifiers.platform && !modifiers.control),
        key: key.to_string(),
        modifiers,
    })
}

fn state(window: &mut Window, cx: &mut App) -> Reply {
    let root = window
        .root::<Root>()
        .flatten()
        .ok_or("the window has no root view")?;
    let view = root
        .read(cx)
        .view()
        .clone()
        .downcast::<ScanWindow>()
        .map_err(|_| "not a scan window".to_string())?;
    Ok(view.read(cx).describe(cx))
}

/// Runs `f` in the window with this id, or says that there is none.
fn in_window<R>(
    id: &str,
    cx: &mut App,
    f: impl FnOnce(&mut Window, &mut App) -> R,
) -> Result<R, String> {
    let id: u64 = id.parse().map_err(|_| format!("{id} is not a window id"))?;
    let handle: AnyWindowHandle = cx
        .windows()
        .into_iter()
        .find(|handle| handle.window_id().as_u64() == id)
        .ok_or_else(|| format!("no window {id}"))?;
    handle
        .update(cx, |_, window, cx| f(window, cx))
        .map_err(|error| error.to_string())
}

/// The window's CoreGraphics window number, which `screencapture -l` takes, and its view.
fn native_window(window: &Window) -> Option<(isize, Retained<AnyObject>)> {
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let view: *mut AnyObject = handle.ns_view.as_ptr().cast();
    // SAFETY: the view is gpui's live NSView, on the main thread; NSView.window and
    // NSWindow.windowNumber are plain getters.
    unsafe {
        let native: *mut AnyObject = msg_send![view, window];
        if native.is_null() {
            return None;
        }
        Some((msg_send![native, windowNumber], Retained::retain(view)?))
    }
}

/// Saves the window as a PNG, without its shadow.
fn capture(number: isize, path: &Path) -> Reply {
    let status = Command::new("screencapture")
        .args(["-x", "-o", "-t", "png", "-l", &number.to_string()])
        .arg(path)
        .status()
        .map_err(|error| format!("screencapture: {error}"))?;
    if status.success() && path.exists() {
        Ok(path.display().to_string())
    } else {
        Err(format!("screencapture failed ({status})"))
    }
}
