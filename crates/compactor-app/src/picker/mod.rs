//! The picker: a small window that lists the mounted volumes, the home folder and the recent
//! folders, and starts a scan of the one chosen. A typed path, a dropped folder and Cmd+O start
//! one too.
//!
//! It has two tab stops, the path field and the list. In the list, arrows and j/k move and Enter
//! scans. The volume list is read again every two seconds while the picker is open, so a disk
//! that mounts or unmounts shows up or goes.

pub mod text;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::root::Root;
use gpui::{
    App, AppContext, Bounds, ClickEvent, Context, Entity, ExternalPaths, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyBinding, KeyDownEvent, ParentElement, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, TitlebarOptions, Window,
    WindowBounds, WindowOptions, actions, div, point, prelude::FluentBuilder, px, relative, size,
};

use crate::material;
use crate::platform::volumes::{self, MountedVolume};
use crate::prefs::{self, Recent};
use crate::text_field::{TextField, TextFieldEvent};
use crate::theme::{self, FOOTER_HEIGHT, HEADER_HEIGHT, Palette, TEXT_SM, TRAFFIC_LIGHTS};
use crate::ui;

actions!(picker, [Previous, Next, Confirm, FocusNext, FocusPrevious]);

const CONTEXT: &str = "Picker";
const LIST: &str = "PickerList";
const WIDTH: f32 = 440.;
const HEIGHT: f32 = 540.;
/// How often the volume list is read while the picker is open.
const VOLUME_POLL: Duration = Duration::from_secs(2);

/// Binds the picker's keys. Call once at startup, after the text field's, so Tab
/// in the path field moves focus instead of completing.
pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", Previous, Some(LIST)),
        KeyBinding::new("k", Previous, Some(LIST)),
        KeyBinding::new("down", Next, Some(LIST)),
        KeyBinding::new("j", Next, Some(LIST)),
        KeyBinding::new("enter", Confirm, Some(LIST)),
    ]);
    bind_focus_keys(CONTEXT, cx);
}

/// Binds Tab and Shift+Tab to move between the tab stops of windows in `context`, also out of a
/// text field.
pub fn bind_focus_keys(context: &str, cx: &mut App) {
    let field = format!("{context} > {}", crate::text_field::CONTEXT);
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, Some(context)),
        KeyBinding::new("shift-tab", FocusPrevious, Some(context)),
        KeyBinding::new("tab", FocusNext, Some(&field)),
        KeyBinding::new("shift-tab", FocusPrevious, Some(&field)),
    ]);
}

/// Shows the picker, opening it when it isn't open.
pub fn show(cx: &mut App) {
    if let Some(handle) = crate::find_window::<Picker>(cx) {
        crate::bring_forward(handle, cx);
        return;
    }
    let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            titlebar: Some(TitlebarOptions {
                title: Some("Compactor".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.), px(18.))),
            }),
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| Picker::new(window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    );
    if let Err(error) = opened {
        eprintln!("compactor: the picker didn't open: {error}");
    }
}

/// One row of the list.
#[derive(Clone)]
enum Target {
    Volume(MountedVolume),
    Home(PathBuf),
    Recent(Recent),
}

impl Target {
    fn path(&self) -> &Path {
        match self {
            Target::Volume(volume) => &volume.mount_point,
            Target::Home(path) => path,
            Target::Recent(recent) => &recent.path,
        }
    }
}

pub struct Picker {
    volumes: Vec<MountedVolume>,
    /// The selected row's path, so the selection stays put when a volume comes or goes.
    selected: Option<PathBuf>,
    list_focus: FocusHandle,
    field: Entity<TextField>,
    /// Why the last scan didn't start, and the field's text at that time.
    error: Option<(SharedString, SharedString)>,
    scroll: ScrollHandle,
    _poll: Task<()>,
    _field: Subscription,
    _appearance: Subscription,
}

impl Picker {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx
            .new(|cx| TextField::new("Path to scan, such as ~/Development", window, cx).bordered());
        let field_events =
            cx.subscribe_in(
                &field,
                window,
                |this, field, event, window, cx| match event {
                    TextFieldEvent::Submit => {
                        let typed = field.read(cx).text();
                        this.scan(&expand(typed), window, cx);
                    }
                    TextFieldEvent::Change => {
                        let typed = field.read(cx).text();
                        if this
                            .error
                            .take_if(|(then, _)| then.as_ref() != typed)
                            .is_some()
                        {
                            cx.notify();
                        }
                    }
                    _ => {}
                },
            );
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(VOLUME_POLL).await;
                let volumes = cx.background_spawn(async { volumes::mounted() }).await;
                let changed = this.update(cx, |this, cx| {
                    if this.volumes != volumes {
                        this.volumes = volumes;
                        cx.notify();
                    }
                });
                if changed.is_err() {
                    break;
                }
            }
        });
        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            theme::system_changed(window.appearance(), cx);
        });
        theme::system_changed(window.appearance(), cx);
        let list_focus = cx.focus_handle().tab_stop(true);
        window.focus(&list_focus, cx);
        let volumes = volumes::mounted();
        Picker {
            selected: volumes.first().map(|volume| volume.mount_point.clone()),
            volumes,
            list_focus,
            field,
            error: None,
            scroll: ScrollHandle::new(),
            _poll: poll,
            _field: field_events,
            _appearance: appearance,
        }
    }

    /// The rows in order: volumes, home, then the recent folders that aren't listed above, so
    /// every row has its own path.
    fn targets(&self, cx: &App) -> Vec<Target> {
        let mut targets: Vec<Target> = self.volumes.iter().cloned().map(Target::Volume).collect();
        targets.push(Target::Home(prefs::home()));
        let listed = targets.len();
        for recent in &prefs::get(cx).recents {
            if targets[..listed]
                .iter()
                .all(|target| target.path() != recent.path)
            {
                targets.push(Target::Recent(recent.clone()));
            }
        }
        targets
    }

    fn selected_index(&self, targets: &[Target]) -> usize {
        self.selected
            .as_deref()
            .and_then(|path| targets.iter().position(|target| target.path() == path))
            .unwrap_or(0)
    }

    fn move_by(&mut self, step: isize, cx: &mut Context<Self>) {
        let targets = self.targets(cx);
        let index = self.selected_index(&targets) as isize + step;
        let index = index.clamp(0, targets.len() as isize - 1) as usize;
        self.selected = Some(targets[index].path().to_path_buf());
        self.error = None;
        self.scroll.scroll_to_item(row_child(&targets, index));
        cx.notify();
    }

    fn previous(&mut self, _: &Previous, _: &mut Window, cx: &mut Context<Self>) {
        self.move_by(-1, cx);
    }

    fn next(&mut self, _: &Next, _: &mut Window, cx: &mut Context<Self>) {
        self.move_by(1, cx);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let targets = self.targets(cx);
        if let Some(target) = targets.get(self.selected_index(&targets)) {
            let path = target.path().to_path_buf();
            self.scan(&path, window, cx);
        }
    }

    /// A character typed on the list starts a path: it goes to the field, which takes the
    /// keyboard. j and k are bound to moving and never arrive here.
    fn type_into_field(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        let Some(typed) = event.keystroke.key_char.as_deref() else {
            return;
        };
        if modifiers.platform || modifiers.control || typed.trim().is_empty() {
            return;
        }
        self.field.update(cx, |field, cx| {
            let text = format!("{}{typed}", field.text());
            field.set_value(&text, window, cx);
            field.focus(window, cx);
        });
        cx.stop_propagation();
    }

    /// Scans `path`, or says why not under the list.
    fn scan(&mut self, path: &Path, _: &mut Window, cx: &mut Context<Self>) {
        let typed = self.field.read(cx).text().to_owned();
        self.error = crate::scan(path, cx).err().map(|error| {
            (
                typed.into(),
                format!("{}: {}", tilde(path), reason(&error)).into(),
            )
        });
        cx.notify();
    }

    fn drop_paths(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths.paths() {
            if path.is_dir() {
                self.scan(path, window, cx);
            }
        }
    }

    /// The picker's state in one line, for the control channel.
    pub fn describe(&self, window: &Window, cx: &App) -> String {
        let targets = self.targets(cx);
        let selected = targets
            .get(self.selected_index(&targets))
            .map_or_else(String::new, |target| target.path().display().to_string());
        let focus = if self.list_focus.is_focused(window) {
            "list"
        } else {
            "field"
        };
        let volumes: Vec<_> = self.volumes.iter().map(|v| v.name.as_str()).collect();
        format!(
            "picker volumes={} focus={focus} field={} error={} selected={selected}",
            volumes.join(","),
            self.field.read(cx).text(),
            self.error.as_ref().map_or("", |(_, error)| error),
        )
    }
}

/// The position of row `index` among the list's children, which put a label before the volumes
/// and before the recent folders.
fn row_child(targets: &[Target], index: usize) -> usize {
    let labels = 1 + usize::from(
        targets[..=index]
            .iter()
            .any(|target| matches!(target, Target::Recent(_))),
    );
    index + labels
}

/// Why a path can't be scanned, in plain words.
fn reason(error: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => "nothing there".into(),
        ErrorKind::NotADirectory => "not a folder".into(),
        ErrorKind::PermissionDenied => "no access".into(),
        _ => error.to_string(),
    }
}

/// Expands a leading `~` and reads a relative path from the home folder.
fn expand(typed: &str) -> PathBuf {
    let typed = typed.trim();
    let home = prefs::home();
    if typed == "~" {
        home
    } else if let Some(rest) = typed.strip_prefix("~/") {
        home.join(rest)
    } else {
        home.join(typed)
    }
}

/// A path with the home folder written as `~`.
fn tilde(path: &Path) -> String {
    match path.strip_prefix(prefs::home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let targets = self.targets(cx);
        let selected = self.selected_index(&targets);
        let list_focused = self.list_focus.is_focused(window);
        let now = SystemTime::now();
        let entity = cx.entity();

        let mut rows = Vec::with_capacity(targets.len() + 2);
        rows.push(label("Volumes", &palette).into_any_element());
        for (index, target) in targets.iter().enumerate() {
            if matches!(target, Target::Recent(_))
                && !matches!(targets[index - 1], Target::Recent(_))
            {
                rows.push(label("Recent", &palette).into_any_element());
            }
            let path = target.path().to_path_buf();
            let entity = entity.clone();
            rows.push(
                row(target, index == selected, list_focused, now, &palette)
                    .id(("target", index))
                    .on_click(move |_: &ClickEvent, window, cx| {
                        entity.update(cx, |this, cx| {
                            this.selected = Some(path.clone());
                            this.scan(&path, window, cx);
                        })
                    })
                    .into_any_element(),
            );
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.frame)
            .text_color(palette.text)
            .font_family(theme::SANS)
            .text_size(theme::TEXT_BASE)
            .key_context(CONTEXT)
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .on_action(|_: &crate::actions::CloseWindow, window, _| window.remove_window())
            .on_drop(cx.listener(Self::drop_paths))
            .child(
                div()
                    .h(HEADER_HEIGHT)
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(TRAFFIC_LIGHTS)
                    .pr(px(12.))
                    .child(div().flex_1().child(self.field.clone())),
            )
            .child(
                div()
                    .id("targets")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .bg(palette.canvas)
                    .border_y_1()
                    .border_color(palette.hairline)
                    .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(palette.hover))
                    .key_context(LIST)
                    .track_focus(&self.list_focus)
                    .on_action(cx.listener(Self::previous))
                    .on_action(cx.listener(Self::next))
                    .on_action(cx.listener(Self::confirm))
                    .on_key_down(cx.listener(Self::type_into_field))
                    .pb(px(8.))
                    .children(rows),
            )
            .children(crate::update_check::notice(&palette, cx))
            .child(footer(self.error.clone().map(|(_, error)| error), &palette))
    }
}

fn label(text: &'static str, palette: &Palette) -> gpui::Div {
    div()
        .px(px(16.))
        .pt(px(14.))
        .pb(px(6.))
        .text_size(TEXT_SM)
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.muted)
        .child(text)
}

fn row(
    target: &Target,
    selected: bool,
    focused: bool,
    now: SystemTime,
    palette: &Palette,
) -> gpui::Div {
    let background = match (selected, focused) {
        (true, true) => Some(palette.selection),
        (true, false) => Some(palette.selection_quiet),
        _ => None,
    };
    let name_color = if selected && focused {
        palette.strong
    } else {
        palette.text
    };
    let base = div()
        .mx(px(8.))
        .px(px(8.))
        .rounded(theme::RADIUS)
        .flex()
        .items_center()
        .gap(px(10.))
        .when_some(background, |row, color| row.bg(color))
        .when(background.is_none(), |row| {
            row.hover(|style| style.bg(palette.hover))
        });
    let name = |text: String| {
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .text_color(name_color)
            .child(text)
    };
    match target {
        Target::Volume(volume) => {
            let share = if volume.capacity == 0 {
                0.
            } else {
                volume.used() as f32 / volume.capacity as f32
            };
            base.h(px(56.))
                .child(ui::icon("volume", px(18.), palette.muted))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(7.))
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(12.))
                                .child(name(volume.name.clone()))
                                .child(
                                    ui::figure(text::used_of(volume.used(), volume.capacity))
                                        .text_size(TEXT_SM)
                                        .text_color(palette.muted),
                                ),
                        )
                        .child(
                            div()
                                .h(px(4.))
                                .w_full()
                                .rounded(px(2.))
                                .bg(palette.hairline)
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(share.clamp(0., 1.)))
                                        .rounded(px(2.))
                                        .bg(palette.accent.bar),
                                ),
                        ),
                )
        }
        Target::Home(path) => base
            .h(px(40.))
            .child(ui::icon("home", px(18.), palette.muted))
            .child(name("Home".into()))
            .child(
                div()
                    .flex_none()
                    .text_size(TEXT_SM)
                    .text_color(palette.muted)
                    .child(path.display().to_string()),
            ),
        Target::Recent(recent) => {
            let folder = recent.path.file_name().map_or_else(
                || recent.path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            let parent = recent.path.parent().map(tilde).unwrap_or_default();
            // The type icon is 16 px; its slot keeps the names in line with the 18 px icons above.
            let icon = material::folder(&folder).render(palette);
            base.h(px(48.))
                .child(
                    div()
                        .w(px(18.))
                        .flex_none()
                        .flex()
                        .justify_center()
                        .children(icon),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(name(folder))
                        .child(
                            div()
                                .text_size(TEXT_SM)
                                .text_color(palette.muted)
                                .text_ellipsis_start()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(parent),
                        ),
                )
                .child(
                    ui::figure(text::ago(recent.scanned, now))
                        .text_size(TEXT_SM)
                        .text_color(palette.muted),
                )
        }
    }
}

/// The keys of the picker, or why the last scan didn't start.
fn footer(error: Option<SharedString>, palette: &Palette) -> gpui::Div {
    let bar = div()
        .h(FOOTER_HEIGHT)
        .flex_none()
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .gap_x(px(18.))
        .px(px(16.))
        .text_size(TEXT_SM)
        .text_color(palette.muted);
    if let Some(error) = error {
        return bar.child(
            div()
                .h(FOOTER_HEIGHT)
                .flex()
                .items_center()
                .min_w_0()
                .truncate()
                .text_color(palette.danger)
                .child(error),
        );
    }
    bar.children(
        [
            ("↩", "Scan"),
            ("⇥", "Path"),
            ("⌘O", "Choose folder"),
            ("⌘,", "Settings"),
        ]
        .into_iter()
        .map(|(keys, label)| {
            div()
                .h(FOOTER_HEIGHT)
                .flex()
                .items_center()
                .gap(px(6.))
                .child(ui::kbd(keys, palette))
                .child(label)
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths_expand_the_home_folder() {
        let home = prefs::home();
        assert_eq!(expand(" ~ "), home);
        assert_eq!(expand("~/Development"), home.join("Development"));
        assert_eq!(expand("Development"), home.join("Development"));
        assert_eq!(expand("/Volumes/Backup"), PathBuf::from("/Volumes/Backup"));
        assert_eq!(tilde(&home.join("a/b")), "~/a/b");
    }
}
