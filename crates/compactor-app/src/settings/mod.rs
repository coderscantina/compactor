//! The settings window (Cmd+,): appearance, accent, default size mode, terminal app, update
//! check and clearing the recent folders. A change is saved and shows in every window at once.
//!
//! Every control is one tab stop; Up and Down move between them too. Left and Right (or h and
//! l) change a choice, Space or Enter flips the switch and presses the button.
//!
//! Later milestones add their own rows with [`add_section`]: milestone 08 adds the root helper
//! there.

use std::rc::Rc;

use compactor_scan::SizeMode;
use gpui::{
    AnyElement, App, AppContext, Bounds, ClickEvent, Context, Div, Entity, FocusHandle, FontWeight,
    Global, InteractiveElement, IntoElement, KeyBinding, ParentElement, Render, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, point, prelude::FluentBuilder, px, size,
};
use gpui_component::Root;

use crate::picker::{self, Confirm, FocusNext, FocusPrevious, Next, Previous};
use crate::prefs::{self, Prefs};
use crate::text_field::{TextField, TextFieldEvent};
use crate::theme::{
    self, AccentPreset, Appearance, HEADER_HEIGHT, Palette, RADIUS, TEXT_SM, TRAFFIC_LIGHTS,
};

const CONTEXT: &str = "Settings";
const CONTROL: &str = "SettingsControl";
const WIDTH: f32 = 540.;
const HEIGHT: f32 = 480.;
const LABEL_WIDTH: f32 = 150.;

/// Binds the settings window's keys. Call once at startup.
pub fn bind(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("left", Previous, Some(CONTROL)),
        KeyBinding::new("h", Previous, Some(CONTROL)),
        KeyBinding::new("right", Next, Some(CONTROL)),
        KeyBinding::new("l", Next, Some(CONTROL)),
        KeyBinding::new("space", Confirm, Some(CONTROL)),
        KeyBinding::new("enter", Confirm, Some(CONTROL)),
        KeyBinding::new("up", FocusPrevious, Some(CONTROL)),
        KeyBinding::new("k", FocusPrevious, Some(CONTROL)),
        KeyBinding::new("down", FocusNext, Some(CONTROL)),
        KeyBinding::new("j", FocusNext, Some(CONTROL)),
    ]);
    picker::bind_focus_keys(CONTEXT, cx);
}

/// A section that a later milestone adds below the built-in rows. `render` draws the section's
/// controls and is called on every frame of the settings window.
pub type SectionRender = Rc<dyn Fn(&Palette, &mut Window, &mut App) -> AnyElement>;

#[derive(Default)]
struct Sections(Vec<(SharedString, SectionRender)>);

impl Global for Sections {}

/// Adds a titled section to the settings window, under the built-in rows. Call at startup.
pub fn add_section(
    title: impl Into<SharedString>,
    render: impl Fn(&Palette, &mut Window, &mut App) -> AnyElement + 'static,
    cx: &mut App,
) {
    cx.default_global::<Sections>()
        .0
        .push((title.into(), Rc::new(render)));
}

/// Shows the settings window, opening it when it isn't open.
pub fn show(cx: &mut App) {
    if let Some(handle) = crate::find_window::<Settings>(cx) {
        crate::bring_forward(handle, cx);
        return;
    }
    let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            is_resizable: false,
            titlebar: Some(TitlebarOptions {
                title: Some("Settings".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.), px(18.))),
            }),
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| Settings::new(window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    );
    if let Err(error) = opened {
        eprintln!("compactor: the settings didn't open: {error}");
    }
}

/// The controls that take focus, in tab order. The terminal field sits between size and
/// update check.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Control {
    Appearance,
    Accent,
    SizeMode,
    UpdateCheck,
    DeletionLog,
    ClearRecents,
}

const APPEARANCES: [(Appearance, &str); 3] = [
    (Appearance::System, "System"),
    (Appearance::Dark, "Dark"),
    (Appearance::Light, "Light"),
];
const SIZE_MODES: [(SizeMode, &str); 2] = [
    (SizeMode::Disk, "Space on disk"),
    (SizeMode::Logical, "Logical"),
];

pub struct Settings {
    focus: [(Control, FocusHandle); 6],
    terminal: Entity<TextField>,
    _terminal: Subscription,
    _appearance: Subscription,
}

impl Settings {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = prefs::terminal_app(cx).to_owned();
        let terminal = cx.new(|cx| {
            TextField::new("Terminal", window, cx)
                .with_value(current)
                .bordered()
        });
        let terminal_events = cx.subscribe(&terminal, |_, field, event, cx| {
            if matches!(event, TextFieldEvent::Change) {
                let name = field.read(cx).text().trim().to_owned();
                prefs::update(cx, |prefs| {
                    prefs.terminal = if name.is_empty() {
                        Prefs::default().terminal
                    } else {
                        name
                    }
                });
            }
        });
        let appearance = cx.observe_window_appearance(window, |_, window, cx| {
            theme::system_changed(window.appearance(), cx);
        });
        let handle = |cx: &mut Context<Self>| cx.focus_handle().tab_stop(true);
        let focus = [
            (Control::Appearance, handle(cx)),
            (Control::Accent, handle(cx)),
            (Control::SizeMode, handle(cx)),
            (Control::UpdateCheck, handle(cx)),
            (Control::DeletionLog, handle(cx)),
            (Control::ClearRecents, handle(cx)),
        ];
        window.focus(&focus[0].1, cx);
        Settings {
            focus,
            terminal,
            _terminal: terminal_events,
            _appearance: appearance,
        }
    }

    fn focus_of(&self, control: Control) -> &FocusHandle {
        &self.focus.iter().find(|(c, _)| *c == control).unwrap().1
    }

    /// Steps the focused control's choice, or presses it with a step of 0.
    fn step(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(control) = self
            .focus
            .iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map(|(control, _)| *control)
        else {
            return;
        };
        change(control, step, cx);
    }

    /// The window's state in one line, for the control channel.
    pub fn describe(&self, window: &Window, cx: &App) -> String {
        let focused = self
            .focus
            .iter()
            .find(|(_, handle)| handle.is_focused(window))
            .map_or_else(|| "terminal".to_string(), |(c, _)| format!("{c:?}"));
        let prefs = prefs::get(cx);
        format!(
            "settings focus={focused} appearance={:?} accent={:?} size_mode={:?} terminal={} \
             update_check={} deletion_log={} recents={}",
            prefs.appearance,
            prefs.accent,
            prefs.size_mode,
            prefs.terminal,
            prefs.update_check,
            prefs.deletion_log,
            prefs.recents.len()
        )
    }
}

/// Moves `control`'s choice by `step` and wraps around, or with a step of 0 flips the switch and
/// presses the button.
fn change(control: Control, step: isize, cx: &mut App) {
    let cycle =
        |index: usize, len: usize| (index as isize + step).rem_euclid(len as isize) as usize;
    let prefs = prefs::get(cx).clone();
    match control {
        Control::Appearance if step != 0 => {
            let index = APPEARANCES
                .iter()
                .position(|(a, _)| *a == prefs.appearance)
                .unwrap_or(0);
            set_appearance(APPEARANCES[cycle(index, APPEARANCES.len())].0, cx);
        }
        Control::Accent if step != 0 => {
            let all = AccentPreset::ALL;
            let index = all.iter().position(|a| *a == prefs.accent).unwrap_or(0);
            set_accent(all[cycle(index, all.len())], cx);
        }
        Control::SizeMode if step != 0 => {
            let index = SIZE_MODES
                .iter()
                .position(|(m, _)| *m == prefs.size_mode)
                .unwrap_or(0);
            let mode = SIZE_MODES[cycle(index, SIZE_MODES.len())].0;
            prefs::update(cx, |prefs| prefs.size_mode = mode);
        }
        Control::UpdateCheck => prefs::update(cx, |prefs| prefs.update_check ^= true),
        Control::DeletionLog => prefs::update(cx, |prefs| prefs.deletion_log ^= true),
        Control::ClearRecents if step == 0 => prefs::update(cx, |prefs| prefs.recents.clear()),
        _ => {}
    }
}

fn set_appearance(appearance: Appearance, cx: &mut App) {
    prefs::update(cx, |prefs| prefs.appearance = appearance);
    theme::set_appearance(appearance, cx);
}

fn set_accent(accent: AccentPreset, cx: &mut App) {
    prefs::update(cx, |prefs| prefs.accent = accent);
    theme::set_accent(accent, cx);
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let prefs = prefs::get(cx).clone();
        let recents = prefs.recents.len();
        let focused = |control: Control| self.focus_of(control).is_focused(window);

        let appearance = segmented(
            "appearance",
            APPEARANCES.map(|(value, label)| (label, value == prefs.appearance, value)),
            focused(Control::Appearance),
            &palette,
            set_appearance,
        );
        let accents = swatches(
            prefs.accent,
            cx.global::<theme::Theme>().mode(),
            focused(Control::Accent),
            &palette,
        );
        let size_mode = segmented(
            "size-mode",
            SIZE_MODES.map(|(value, label)| (label, value == prefs.size_mode, value)),
            focused(Control::SizeMode),
            &palette,
            |mode, cx| prefs::update(cx, |prefs| prefs.size_mode = mode),
        );
        let update_check = switch(
            prefs.update_check,
            "Check once a day for a new release",
            focused(Control::UpdateCheck),
            &palette,
        );
        let deletion_log = switch(
            prefs.deletion_log,
            "Keep a log of what Apply removes",
            focused(Control::DeletionLog),
            &palette,
        );
        let clear = button(
            "Clear",
            recents > 0,
            focused(Control::ClearRecents),
            &palette,
        );
        let recents_text = match recents {
            0 => "None".to_string(),
            1 => "1 folder".to_string(),
            n => format!("{n} folders"),
        };

        let sections: Vec<_> = cx
            .try_global::<Sections>()
            .map(|sections| sections.0.clone())
            .unwrap_or_default();
        let extra: Vec<AnyElement> = sections
            .iter()
            .map(|(title, render)| row(title.clone(), render(&palette, window, cx), &palette))
            .map(IntoElement::into_any_element)
            .collect();

        let control = |control: Control, element: Stateful<Div>| {
            element
                .key_context(CONTROL)
                .track_focus(self.focus_of(control))
                .on_action(cx.listener(|this, _: &Previous, window, cx| this.step(-1, window, cx)))
                .on_action(cx.listener(|this, _: &Next, window, cx| this.step(1, window, cx)))
                .on_action(cx.listener(|this, _: &Confirm, window, cx| this.step(0, window, cx)))
        };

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
            .child(
                div()
                    .h(HEADER_HEIGHT)
                    .flex_none()
                    .flex()
                    .items_center()
                    .pl(TRAFFIC_LIGHTS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.strong)
                    .child("Settings"),
            )
            .child(
                div()
                    .id("settings")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(palette.canvas)
                    .border_t_1()
                    .border_color(palette.hairline)
                    .py(px(10.))
                    .child(row(
                        "Appearance",
                        control(Control::Appearance, appearance),
                        &palette,
                    ))
                    .child(row("Accent", control(Control::Accent, accents), &palette))
                    .child(row(
                        "Default size",
                        control(Control::SizeMode, size_mode),
                        &palette,
                    ))
                    .child(row(
                        "Terminal app",
                        div().w(px(220.)).child(self.terminal.clone()),
                        &palette,
                    ))
                    .child(row(
                        "Updates",
                        control(Control::UpdateCheck, update_check).on_click(cx.listener(
                            |_, _: &ClickEvent, _, cx| change(Control::UpdateCheck, 0, cx),
                        )),
                        &palette,
                    ))
                    .child(row(
                        "Deletion log",
                        control(Control::DeletionLog, deletion_log).on_click(cx.listener(
                            |_, _: &ClickEvent, _, cx| change(Control::DeletionLog, 0, cx),
                        )),
                        &palette,
                    ))
                    .child(row(
                        "Recent folders",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .child(control(Control::ClearRecents, clear).on_click(cx.listener(
                                |_, _: &ClickEvent, _, cx| change(Control::ClearRecents, 0, cx),
                            )))
                            .child(
                                div()
                                    .text_size(TEXT_SM)
                                    .text_color(palette.muted)
                                    .child(recents_text),
                            ),
                        &palette,
                    ))
                    .children(extra),
            )
            .children(crate::update_check::notice(&palette, cx))
    }
}

/// A row: the label on the left, the control on the right.
fn row(label: impl Into<SharedString>, control: impl IntoElement, palette: &Palette) -> Div {
    div()
        .min_h(px(44.))
        .px(px(24.))
        .flex()
        .items_center()
        .child(
            div()
                .w(px(LABEL_WIDTH))
                .flex_none()
                .text_color(palette.muted)
                .child(label.into()),
        )
        .child(div().flex_1().min_w_0().flex().child(control))
}

/// The 1 px ring a focused control wears on its edge. Unfocused, a filled control keeps a
/// hairline and an open one (swatches, the switch) none.
fn ring<E: Styled>(element: E, focused: bool, filled: bool, palette: &Palette) -> E {
    let idle = if filled {
        palette.hairline
    } else {
        gpui::transparent_black().into()
    };
    element
        .border_1()
        .border_color(if focused { palette.accent.bar } else { idle })
}

/// A row of options with the chosen one raised, as a segmented control.
fn segmented<T: Copy + 'static, const N: usize>(
    id: &'static str,
    options: [(&'static str, bool, T); N],
    focused: bool,
    palette: &Palette,
    choose: fn(T, &mut App),
) -> Stateful<Div> {
    ring(
        div()
            .id(id)
            .flex()
            .p(px(2.))
            .gap(px(2.))
            .rounded(RADIUS)
            .bg(palette.frame),
        focused,
        true,
        palette,
    )
    .children(
        options
            .into_iter()
            .enumerate()
            .map(|(index, (label, chosen, value))| {
                div()
                    .id((id, index))
                    .h(px(28.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .text_size(TEXT_SM)
                    .map(|option| {
                        if chosen {
                            option
                                .bg(palette.selection)
                                .text_color(palette.strong)
                                .font_weight(FontWeight::MEDIUM)
                        } else {
                            option
                                .text_color(palette.muted)
                                .hover(|style| style.text_color(palette.text))
                        }
                    })
                    .on_click(move |_: &ClickEvent, _, cx| choose(value, cx))
                    .child(label)
            }),
    )
}

/// The accent presets as swatches, the chosen one ringed, its name beside them.
fn swatches(
    chosen: AccentPreset,
    mode: theme::Mode,
    focused: bool,
    palette: &Palette,
) -> Stateful<Div> {
    ring(
        div()
            .id("accents")
            .h(px(34.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(RADIUS),
        focused,
        false,
        palette,
    )
    .children(AccentPreset::ALL.into_iter().map(|accent| {
        let colors = accent.colors(mode);
        div()
            .id(accent.label())
            .size(px(22.))
            .p(px(2.))
            .rounded_full()
            .border_2()
            .border_color(if accent == chosen {
                palette.strong
            } else {
                gpui::transparent_black().into()
            })
            .on_click(move |_: &ClickEvent, _, cx| set_accent(accent, cx))
            .child(div().size_full().rounded_full().bg(colors.bar))
    }))
    .child(
        div()
            .pl(px(4.))
            .text_size(TEXT_SM)
            .text_color(palette.text)
            .child(chosen.label()),
    )
}

/// An on/off switch with its label.
fn switch(on: bool, label: &'static str, focused: bool, palette: &Palette) -> Stateful<Div> {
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
    ring(
        div()
            .id("update-check")
            .h(px(30.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(RADIUS),
        focused,
        false,
        palette,
    )
    .child(track)
    .child(div().text_size(TEXT_SM).child(label))
}

/// A plain button, faint when there is nothing to do.
fn button(label: &'static str, enabled: bool, focused: bool, palette: &Palette) -> Stateful<Div> {
    ring(
        div()
            .id(label)
            .h(px(28.))
            .px(px(12.))
            .flex()
            .items_center()
            .rounded(RADIUS)
            .bg(palette.raised)
            .text_size(TEXT_SM)
            .font_weight(FontWeight::MEDIUM)
            .text_color(if enabled { palette.text } else { palette.faint })
            .when(enabled, |button| {
                button.hover(|style| style.bg(palette.selection))
            }),
        focused,
        true,
        palette,
    )
    .child(label)
}
