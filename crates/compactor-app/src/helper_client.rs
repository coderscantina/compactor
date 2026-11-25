//! The root helper from the app's side: registering it with `SMAppService`, the scanner's
//! [`DirSource`] and the basket's delete through it, the offer strip in a scan window and the
//! "Root helper" section in settings.
//!
//! Nothing is registered until the user asks. Registering puts the helper in System Settings'
//! login items, where macOS asks for an admin password to approve it. Only while its status is
//! enabled does the scanner read blocked folders through it and the basket send it the items
//! the user can't remove. The client checks the helper's signature on every reply, see
//! `compactor_helper::client`. Each Apply that sends it items first gets the delete right of
//! `compactor_helper::auth`, so macOS asks for an administrator's password once per Apply.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use compactor_helper::auth::{self, AskError, Authorization, ExternalForm};
use compactor_helper::client::{Client, ClientError};
use compactor_helper::protocol::{Reply, Request};
use compactor_scan::{DirSource, RawEntry};
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, EntityId, FocusHandle, FontWeight, Global,
    InteractiveElement, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, rc::autoreleasepool};
use objc2_foundation::{NSError, NSString};

use crate::basket::HelperDelete;
use crate::basket::apply::Outcome;
use crate::fs_ops::{self, Access};
use crate::platform::full_disk_access;
use crate::scan_window::ScanWindow;
use crate::theme::{Palette, RADIUS, TEXT_SM};
use crate::{basket, picker, prefs, settings, ui};

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

/// `SMAppServiceStatus`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    NotRegistered,
    Enabled,
    /// Registered, waiting for the user to approve it in System Settings.
    RequiresApproval,
    /// The bundle holds no helper, as in a build run outside `Compactor.app`.
    NotFound,
}

/// How often the status is read again while it waits for approval.
const APPROVAL_POLL: Duration = Duration::from_secs(2);
const HEIGHT: f32 = 40.;

/// Whether the helper may be asked. Read on the scanner's threads.
static ENABLED: AtomicBool = AtomicBool::new(false);
/// Set when the helper answered with another protocol version.
static OUT_OF_DATE: AtomicBool = AtomicBool::new(false);
/// Set when the helper didn't answer or failed the signature check, so a scan with many
/// blocked folders doesn't wait for each. Cleared when the status is read again.
static UNREACHABLE: AtomicBool = AtomicBool::new(false);
/// Set when the helper refused because the user isn't an administrator. Cleared with
/// [`UNREACHABLE`].
static NOT_ADMIN: AtomicBool = AtomicBool::new(false);
static CLIENT: LazyLock<Client> = LazyLock::new(Client::system);
/// Read once: macOS applies a new grant to a running app only after a restart.
static FULL_DISK_ACCESS: LazyLock<bool> =
    LazyLock::new(|| full_disk_access::granted(&prefs::home()));

struct State {
    status: Status,
    /// The user pressed "Enable the helper" in this run.
    offered: bool,
    polling: bool,
    /// The last register or unregister failure, for settings.
    error: Option<SharedString>,
    focus: FocusHandle,
    /// Per scan window: the basket length last checked and whether it held items only the
    /// helper can remove.
    baskets: HashMap<EntityId, (usize, bool)>,
}

impl Global for State {}

/// Reads the status, routes the basket to the helper when it is enabled and adds the settings
/// section. Call once at startup, after the basket and the settings.
pub fn init(cx: &mut App) {
    let focus = cx.focus_handle().tab_stop(true);
    cx.set_global(State {
        status: Status::NotFound,
        offered: false,
        polling: false,
        error: None,
        focus,
        baskets: HashMap::new(),
    });
    set_status(status(), cx);
    settings::add_section("Root helper", section, cx);
}

/// The source the scanner reads blocked folders from. It asks the helper only while the
/// helper is enabled, so every scan window gets it.
pub fn dir_source() -> Arc<dyn DirSource> {
    Arc::new(HelperDirs)
}

struct HelperDirs;

impl DirSource for HelperDirs {
    fn read_dir(&self, path: &Path) -> io::Result<Vec<RawEntry>> {
        if !ENABLED.load(Ordering::Relaxed) || UNREACHABLE.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        match send(&Request::ReadDir { path: path.into() })? {
            Reply::Entries(entries) => Ok(entries),
            Reply::Failed(failure) => Err(failure.into()),
            _ => Err(unexpected()),
        }
    }
}

/// Opens the helper for one Apply on the Apply's thread: macOS asks for an administrator's
/// password, and every delete of the Apply carries the answer. The authorization ends when the
/// returned delete is dropped after the Apply.
fn open() -> Result<HelperDelete, Outcome> {
    let failed = |reason: String| Outcome::Failed {
        reason,
        partial: false,
    };
    if !ENABLED.load(Ordering::Relaxed) {
        return Err(failed("The helper is off".into()));
    }
    let authorization = Authorization::ask().map_err(|error| match error {
        AskError::Cancelled | AskError::Denied => Outcome::Unauthorized,
        AskError::Failed(status) => failed(format!("The password prompt failed ({status})")),
    })?;
    Ok(Box::new(move |path| {
        delete(path, authorization.external_form())
    }))
}

/// Deletes one item for good through the helper.
fn delete(path: &Path, authorization: &ExternalForm) -> io::Result<()> {
    if !ENABLED.load(Ordering::Relaxed) {
        return Err(io::Error::other("The helper is off"));
    }
    match send(&Request::Delete {
        authorization: *authorization,
        paths: vec![path.into()],
    })? {
        Reply::Deleted(mut results) if results.len() == 1 => {
            results.pop().expect("one result").map_err(io::Error::from)
        }
        _ => Err(unexpected()),
    }
}

fn send(request: &Request) -> io::Result<Reply> {
    CLIENT.send(request).map_err(|error| {
        match error {
            ClientError::Version => OUT_OF_DATE.store(true, Ordering::Relaxed),
            ClientError::Unavailable | ClientError::Untrusted => {
                UNREACHABLE.store(true, Ordering::Relaxed)
            }
            ClientError::NotAdmin => {
                NOT_ADMIN.store(true, Ordering::Relaxed);
                UNREACHABLE.store(true, Ordering::Relaxed);
            }
            _ => {}
        }
        io::Error::other(error.to_string())
    })
}

fn unexpected() -> io::Error {
    io::Error::other("The helper sent an unexpected reply")
}

/// `SMAppService.daemon(plistName:)` for the helper's plist in the bundle.
fn service() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"SMAppService")?;
    let name = NSString::from_str(compactor_helper::PLIST);
    // SAFETY: the class method takes an NSString and returns a new service object.
    unsafe { msg_send![class, daemonServiceWithPlistName: &*name] }
}

/// The helper's registration status. `SMAppService` also says "not found" for a helper that
/// was never registered, so whether the bundle holds the helper decides that case.
pub fn status() -> Status {
    let status = autoreleasepool(|_| {
        let Some(service) = service() else {
            return Status::NotFound;
        };
        // SAFETY: `status` is a read-only NSInteger property.
        let status: isize = unsafe { msg_send![&*service, status] };
        match status {
            0 => Status::NotRegistered,
            1 => Status::Enabled,
            2 => Status::RequiresApproval,
            _ => Status::NotFound,
        }
    });
    match status {
        Status::NotFound if *BUNDLED => Status::NotRegistered,
        Status::NotRegistered | Status::NotFound if !*BUNDLED => Status::NotFound,
        status => status,
    }
}

/// Whether the app runs from a bundle that holds the helper and its launchd plist.
static BUNDLED: LazyLock<bool> = LazyLock::new(|| {
    let Some(contents) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.to_path_buf()))
    else {
        return false;
    };
    contents.join("MacOS/compactor-helper").is_file()
        && contents
            .join("Library/LaunchDaemons")
            .join(compactor_helper::PLIST)
            .is_file()
});

/// Why the helper can't be enabled from where the app runs.
const MOVE_TO_APPLICATIONS: &str = "Move Compactor to the Applications folder to enable the helper";

/// Whether the app's bundle is in the Applications folder, by its real path. A translocated
/// copy, one on a disk image or in a build folder isn't, and none of them may register the
/// helper: launchd would run as root whatever binary sits at that path later.
static IN_APPLICATIONS: LazyLock<bool> = LazyLock::new(|| {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .ok()
        .and_then(|exe| Some(exe.parent()?.parent()?.parent()?.to_path_buf()))
        .is_some_and(|bundle| in_applications(&bundle))
});

fn in_applications(bundle: &Path) -> bool {
    let applications = Path::new("/Applications");
    bundle.starts_with(applications)
        && bundle != applications
        && bundle
            .extension()
            .is_some_and(|extension| extension == "app")
}

/// Registers the helper with launchd. macOS then lists it in the login items, where the user
/// approves it with an admin password. Only from the Applications folder.
fn register() -> Result<(), String> {
    if !*IN_APPLICATIONS {
        return Err(MOVE_TO_APPLICATIONS.into());
    }
    call(|service| {
        // SAFETY: `registerAndReturnError:` returns a BOOL and fills the error on failure.
        unsafe { msg_send![service, registerAndReturnError: _] }
    })
}

/// Unregisters the helper. launchd stops it and removes its job. The helper's delete right
/// then goes from the authorization database on a thread of its own, since macOS asks for an
/// administrator's password for that. Cancelled, the right stays, and it only ever asks for a
/// password.
fn unregister() -> Result<(), String> {
    call(|service| {
        // SAFETY: as in `register`.
        unsafe { msg_send![service, unregisterAndReturnError: _] }
    })?;
    std::thread::spawn(|| {
        if auth::right_exists()
            && let Err(status) = auth::remove_right()
            && status != auth::CANCELED
        {
            eprintln!("compactor: could not remove the helper's delete right: {status}");
        }
    });
    Ok(())
}

fn call(method: impl FnOnce(&AnyObject) -> Result<(), Retained<NSError>>) -> Result<(), String> {
    autoreleasepool(|_| {
        let service = service().ok_or("This build has no helper")?;
        method(&service).map_err(|error| error.localizedDescription().to_string())
    })
}

/// Opens the login items in System Settings, where the user approves the helper.
fn open_login_items() {
    if let Some(class) = AnyClass::get(c"SMAppService") {
        // SAFETY: a class method without arguments.
        let _: () = unsafe { msg_send![class, openSystemSettingsLoginItems] };
    }
}

fn set_status(new: Status, cx: &mut App) {
    ENABLED.store(new == Status::Enabled, Ordering::Relaxed);
    UNREACHABLE.store(false, Ordering::Relaxed);
    NOT_ADMIN.store(false, Ordering::Relaxed);
    if new == Status::Enabled {
        OUT_OF_DATE.store(false, Ordering::Relaxed);
        basket::set_helper(Arc::new(open), cx);
    } else {
        basket::clear_helper(cx);
    }
    let state = cx.global_mut::<State>();
    state.status = new;
    if new == Status::RequiresApproval && !state.polling {
        state.polling = true;
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(APPROVAL_POLL).await;
                let now = status();
                cx.update(|cx| set_status(now, cx));
                if now != Status::RequiresApproval {
                    break;
                }
            }
            cx.update(|cx| cx.global_mut::<State>().polling = false);
        })
        .detach();
    }
    cx.refresh_windows();
}

/// Registers the helper, or unregisters it when `on` is false, and records a failure.
fn switch(on: bool, cx: &mut App) {
    let result = if on { register() } else { unregister() };
    cx.global_mut::<State>().error = result.err().map(SharedString::from);
    let now = status();
    set_status(now, cx);
    if on && now == Status::RequiresApproval {
        open_login_items();
    }
}

/// The offer strip under a scan window's header: shown when a finished scan has blocked
/// folders that Full Disk Access doesn't explain, or the basket holds items only the helper
/// can remove, while the helper isn't enabled.
pub fn offer(window: &ScanWindow, palette: &Palette, cx: &mut Context<ScanWindow>) -> Option<Div> {
    let (status, offered) = {
        let state = cx.global::<State>();
        (state.status, state.offered)
    };
    let waiting = match status {
        Status::NotRegistered => false,
        Status::RequiresApproval => true,
        Status::Enabled | Status::NotFound => return None,
    };
    if offered && !waiting || !prefs::get(cx).helper_hint {
        return None;
    }
    let blocked =
        !window.is_scanning() && *FULL_DISK_ACCESS && window.scan().read().blocked_count() > 0;
    let entity = cx.entity_id();
    let text = if needs_helper(window, entity, cx) {
        "Only the root helper can remove some marked items."
    } else if blocked {
        "Only the root helper can read some blocked folders."
    } else {
        return None;
    };
    let (text, action) = if waiting {
        (
            "Approve the root helper in the login items.",
            Some("Open Login Items"),
        )
    } else if !*IN_APPLICATIONS {
        (MOVE_TO_APPLICATIONS, None)
    } else {
        (text, Some("Enable the helper"))
    };
    Some(
        div()
            .h(px(HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .border_t_1()
            .border_color(palette.hairline)
            .text_size(TEXT_SM)
            .child(ui::icon("lock", px(14.), palette.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.text)
                    .child(text),
            )
            .when_some(action, |strip, action| {
                strip.child(
                    button("helper-enable", action)
                        .bg(palette.raised)
                        .border_1()
                        .border_color(palette.hairline)
                        .text_color(palette.strong)
                        .hover(|style| style.bg(palette.selection))
                        .on_click(move |_: &ClickEvent, _, cx| {
                            cx.global_mut::<State>().offered = true;
                            if waiting {
                                open_login_items();
                            } else {
                                switch(true, cx);
                            }
                        }),
                )
            })
            .child(
                button("helper-dismiss", "Don't show again")
                    .text_color(palette.muted)
                    .hover(|style| style.text_color(palette.text))
                    .on_click(|_: &ClickEvent, _, cx| {
                        prefs::update(cx, |prefs| prefs.helper_hint = false);
                    }),
            ),
    )
}

/// Whether the window's basket holds an item only the helper can remove. Checked again only
/// when the basket's length changes.
fn needs_helper(window: &ScanWindow, entity: EntityId, cx: &mut App) -> bool {
    let Some(panel) = window.basket() else {
        return false;
    };
    let len = panel.read(cx).len();
    if let Some((checked, needs)) = cx.global::<State>().baskets.get(&entity)
        && *checked == len
    {
        return *needs;
    }
    let needs = panel
        .read(cx)
        .basket()
        .items()
        .iter()
        .any(|item| matches!(fs_ops::access(&item.path), Access::NeedsHelper(_)));
    cx.global_mut::<State>()
        .baskets
        .insert(entity, (len, needs));
    needs
}

/// The settings section: a switch that registers and unregisters the helper, and its status.
fn section(palette: &Palette, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = cx.global::<State>();
    let status = state.status;
    let on = matches!(status, Status::Enabled | Status::RequiresApproval);
    // Switching it off always works; switching it on only from the Applications folder.
    let available = status != Status::NotFound && (on || *IN_APPLICATIONS);
    let focused = state.focus.is_focused(window);
    let line: SharedString = match (&state.error, status) {
        (Some(error), _) => error.clone(),
        (None, Status::Enabled) if NOT_ADMIN.load(Ordering::Relaxed) => {
            ClientError::NotAdmin.to_string().into()
        }
        (None, Status::Enabled) if UNREACHABLE.load(Ordering::Relaxed) => {
            "Enabled, but it didn't answer. Switch it off and on again.".into()
        }
        _ if OUT_OF_DATE.load(Ordering::Relaxed) => {
            "From another version of Compactor. Switch it off and on to register it again.".into()
        }
        (None, Status::Enabled) => {
            "Reads and removes what belongs to the system or others. Removing asks for an admin password.".into()
        }
        (None, Status::RequiresApproval) => "Waiting for approval in the login items.".into(),
        (None, Status::NotRegistered) if !*IN_APPLICATIONS => MOVE_TO_APPLICATIONS.into(),
        (None, Status::NotRegistered) => "Off. Turning it on asks for an admin password.".into(),
        (None, Status::NotFound) => "Not part of this build.".into(),
    };
    let track = div()
        .w(px(32.))
        .h(px(18.))
        .p(px(2.))
        .flex()
        .rounded(px(9.))
        .bg(if on {
            palette.accent.fill
        } else {
            palette.selection
        })
        .when(on, |track| track.justify_end())
        .child(div().size(px(14.)).rounded_full().bg(if on {
            palette.accent.on_fill
        } else {
            palette.muted
        }));
    let toggle = move |cx: &mut App| {
        if available {
            switch(!on, cx);
        }
    };
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .py(px(8.))
        .child(
            div()
                .id("root-helper")
                .key_context("SettingsControl")
                .track_focus(&state.focus)
                .on_action(move |_: &picker::Confirm, _, cx| toggle(cx))
                .on_click(move |_: &ClickEvent, _, cx| toggle(cx))
                .h(px(30.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(RADIUS)
                .border_1()
                .border_color(if focused {
                    palette.accent.bar
                } else {
                    gpui::transparent_black().into()
                })
                .when(!available, |row| row.opacity(0.5))
                .child(track)
                .child(
                    div()
                        .text_size(TEXT_SM)
                        .child("Read and remove what only root can"),
                ),
        )
        .child(
            div()
                .px(px(8.))
                .text_size(TEXT_SM)
                .text_color(palette.muted)
                .child(line),
        )
        .when(status == Status::RequiresApproval, |section| {
            section.child(
                div().px(px(8.)).child(
                    button("helper-login-items", "Open Login Items")
                        .bg(palette.raised)
                        .text_color(palette.text)
                        .hover(|style| style.bg(palette.selection))
                        .on_click(|_: &ClickEvent, _, _| open_login_items()),
                ),
            )
        })
        .into_any_element()
}

fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(RADIUS)
        .font_weight(FontWeight::MEDIUM)
        .child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bundle_in_the_applications_folder_may_register() {
        for bundle in [
            "/Applications/Compactor.app",
            "/Applications/Utilities/Compactor.app",
        ] {
            assert!(in_applications(Path::new(bundle)), "{bundle}");
        }
        for bundle in [
            "/Applications",
            "/Volumes/Compactor/Compactor.app",
            "/private/var/folders/x/y/T/AppTranslocation/z/d/Compactor.app",
            "/Users/me/Development/compactor/dist/Compactor.app",
            "/ApplicationsX/Compactor.app",
            "/Applications/Compactor",
        ] {
            assert!(!in_applications(Path::new(bundle)), "{bundle}");
        }
    }
}
