//! The command palette (Cmd+K): every row of the key map with its shortcut, but for moving up
//! and down, fuzzy matched on the label. Actions that don't apply to the selection or to where the keyboard was are shown
//! disabled. Running one closes the palette, gives the keyboard back and dispatches the action
//! from there, so it takes the same path as its key.

use std::sync::LazyLock;

use crate::text_field::TextField;
use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, KeyContext, ParentElement,
    Pixels, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px,
};

use super::ScanWindow;
use super::overlay::{self, Kind};
use crate::actions::{Binding, CommandPalette, KEY_MAP, MoveDown, MoveUp};
use crate::fuzzy::Matcher;
use crate::theme::{self, Palette as Colors, ROW_HEIGHT};
use crate::ui;

/// One entry per action and label, with its first key as glyphs, or none for an action without a
/// key. An action bound to several keys, such as Quick Look, is listed once.
static COMMANDS: LazyLock<Vec<(&'static Binding, String)>> = LazyLock::new(|| {
    let mut commands: Vec<(&'static Binding, String)> = Vec::new();
    for binding in KEY_MAP {
        let name = (binding.action)().name();
        // Moving a row is what the arrows do; as a command it would only lead the list.
        let action = (binding.action)();
        if action.as_any().is::<MoveDown>() || action.as_any().is::<MoveUp>() {
            continue;
        }
        let listed = commands
            .iter()
            .any(|(other, _)| other.label == binding.label && (other.action)().name() == name);
        if !listed {
            let keys = binding
                .keys
                .first()
                .map_or_else(String::new, |keys| overlay::glyphs(keys));
            commands.push((binding, keys));
        }
    }
    commands
});

struct Command {
    binding: &'static Binding,
    keys: &'static str,
    enabled: bool,
}

pub(super) struct Palette {
    pub(super) input: Entity<TextField>,
    commands: Vec<Command>,
    /// Indices into `commands` that match the query, best first.
    shown: Vec<usize>,
    /// An index into `shown`, always an enabled command.
    selected: Option<usize>,
    scroll: ScrollHandle,
    _field: Subscription,
}

impl Palette {
    pub(super) fn query_changed(&mut self, cx: &App) {
        let query = overlay::text(&self.input, cx);
        let mut matcher = Matcher::new(&query);
        let mut scored: Vec<(i32, usize)> = self
            .commands
            .iter()
            .enumerate()
            .filter_map(|(index, command)| {
                matcher
                    .score(command.binding.label)
                    .map(|score| (score, index))
            })
            .collect();
        // Stable, so equal scores keep the key map's order.
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        self.shown = scored.into_iter().map(|(_, index)| index).collect();
        self.selected = self
            .shown
            .iter()
            .position(|index| self.commands[*index].enabled);
        self.scroll.scroll_to_item(0);
    }

    /// Moves to the next enabled command in that direction, stopping at the ends.
    pub(super) fn move_by(&mut self, delta: isize) {
        let Some(mut at) = self.selected else {
            return;
        };
        let enabled = |at: usize| self.commands[self.shown[at]].enabled;
        let mut next = at;
        while let Some(step) = next
            .checked_add_signed(delta)
            .filter(|n| *n < self.shown.len())
        {
            next = step;
            if enabled(next) {
                at = next;
                break;
            }
        }
        self.selected = Some(at);
        self.scroll.scroll_to_item(at);
    }

    fn selected_binding(&self) -> Option<&'static Binding> {
        let command = &self.commands[*self.shown.get(self.selected?)?];
        command.enabled.then_some(command.binding)
    }

    pub(super) fn describe(&self, cx: &App) -> String {
        format!(
            " overlay=palette query={:?} shown={} enabled={} selected={:?}",
            overlay::text(&self.input, cx),
            self.shown.len(),
            self.shown
                .iter()
                .filter(|index| self.commands[**index].enabled)
                .count(),
            self.selected_binding().map_or("", |binding| binding.label),
        )
    }

    pub(super) fn render(
        &self,
        height: Pixels,
        colors: &Colors,
        cx: &mut Context<ScanWindow>,
    ) -> Option<AnyElement> {
        if self.shown.is_empty() {
            return Some(overlay::note("No command matches", colors.muted).into_any_element());
        }
        let rows = self.shown.iter().enumerate().map(|(at, index)| {
            let command = &self.commands[*index];
            let selected = self.selected == Some(at);
            let index = *index;
            div()
                .id(("command", index))
                .h(ROW_HEIGHT)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(10.))
                .rounded(theme::RADIUS)
                .text_color(if command.enabled {
                    colors.text
                } else {
                    colors.faint
                })
                .when(selected, |row| {
                    row.bg(colors.selection).text_color(colors.strong)
                })
                .when(command.enabled && !selected, |row| {
                    row.hover(|style| style.bg(colors.hover))
                })
                .when(command.enabled, |row| {
                    row.on_click(cx.listener(move |this, _, window, cx| {
                        this.run_command(index, window, cx);
                    }))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(command.binding.label),
                )
                .when(!command.keys.is_empty(), |row| {
                    row.child(ui::kbd(command.keys, colors))
                })
        });
        Some(
            div()
                .id("commands")
                .max_h(height)
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .p(px(6.))
                .flex()
                .flex_col()
                .children(rows)
                .into_any_element(),
        )
    }
}

impl ScanWindow {
    pub(super) fn command_palette(
        &mut self,
        _: &CommandPalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(overlay::Overlay {
            kind: Kind::Palette(_),
            ..
        }) = &self.overlay
        {
            self.close_overlay(window, cx);
            return;
        }
        // An overlay that is open answers for the keyboard's place underneath it.
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        let selection = self.footer_selection(&self.scan.read(), window, cx);
        let contexts: Vec<KeyContext> = window.context_stack();
        let commands = COMMANDS
            .iter()
            .map(|(binding, keys)| {
                let reachable = binding.context.is_none_or(|context| {
                    contexts.iter().any(|stack| stack.contains(context))
                        && window.is_action_available(&*(binding.action)(), cx)
                });
                Command {
                    binding,
                    keys,
                    enabled: reachable && binding.applies(selection),
                }
            })
            .collect();
        let (input, field) = overlay::field("Type a command", "", window, cx);
        let mut palette = Palette {
            input,
            commands,
            shown: Vec::new(),
            selected: None,
            scroll: ScrollHandle::new(),
            _field: field,
        };
        palette.query_changed(cx);
        self.open_overlay(Kind::Palette(palette), window, cx);
    }

    pub(super) fn run_palette_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(overlay::Overlay {
            kind: Kind::Palette(palette),
            ..
        }) = &self.overlay
        else {
            return;
        };
        if let Some(binding) = palette.selected_binding() {
            self.close_overlay(window, cx);
            window.dispatch_action((binding.action)(), cx);
        }
    }

    fn run_command(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay::Overlay {
            kind: Kind::Palette(palette),
            ..
        }) = &mut self.overlay
            && let Some(at) = palette.shown.iter().position(|shown| *shown == index)
        {
            palette.selected = Some(at);
            self.run_palette_selection(window, cx);
        }
    }
}
