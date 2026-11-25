//! A single-line text field on raw gpui: cursor, selection, word moves, clipboard, undo and IME
//! composition through gpui's input handler.
//!
//! [`Buffer`] holds the text, the selection and the undo history, and has no window in it. The
//! [`TextField`] view draws it and turns keys, the mouse and the platform's input handler into
//! buffer edits. It emits [`TextFieldEvent`]s and owns Enter and Cmd+C, so a field never
//! passes them to the window behind it. Up, Down and Tab are actions of their own that a card
//! around the field can capture before the field moves the cursor.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, ContentMask, Context, CursorStyle, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, Hsla,
    InspectorElementId, InteractiveElement, IntoElement, KeyBinding, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Pixels, Point, Render,
    ShapedLine, SharedString, Style, Styled, Subscription, TextAlign, TextRun, UTF16Selection,
    UnderlineStyle, Window, actions, div, fill, point, prelude::FluentBuilder, px, relative, rgb,
    rgba, size,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::theme::{self, Mode, RADIUS, TEXT_BASE};

actions!(
    text_field,
    [
        Backspace,
        Delete,
        DeleteWordBack,
        DeleteWordForward,
        DeleteToStart,
        Left,
        Right,
        WordLeft,
        WordRight,
        Home,
        End,
        SelectLeft,
        SelectRight,
        SelectWordLeft,
        SelectWordRight,
        SelectHome,
        SelectEnd,
        SelectAll,
        Copy,
        Cut,
        Paste,
        Undo,
        Redo,
        Submit,
        ShowCharacterPalette,
        MoveUp,
        MoveDown,
        FieldTab,
    ]
);

/// The key context of every field. Bindings that must win inside a field name it, such as
/// `Picker > TextField`.
pub const CONTEXT: &str = "TextField";

/// Binds the field's keys. Call once at startup, before the keys of the windows that hold fields,
/// so those can take Tab.
pub fn bind(cx: &mut App) {
    let bindings = vec![
        KeyBinding::new("backspace", Backspace, Some(CONTEXT)),
        KeyBinding::new("delete", Delete, Some(CONTEXT)),
        KeyBinding::new("alt-backspace", DeleteWordBack, Some(CONTEXT)),
        KeyBinding::new("alt-delete", DeleteWordForward, Some(CONTEXT)),
        KeyBinding::new("cmd-backspace", DeleteToStart, Some(CONTEXT)),
        KeyBinding::new("left", Left, Some(CONTEXT)),
        KeyBinding::new("right", Right, Some(CONTEXT)),
        KeyBinding::new("alt-left", WordLeft, Some(CONTEXT)),
        KeyBinding::new("alt-right", WordRight, Some(CONTEXT)),
        KeyBinding::new("cmd-left", Home, Some(CONTEXT)),
        KeyBinding::new("home", Home, Some(CONTEXT)),
        KeyBinding::new("ctrl-a", Home, Some(CONTEXT)),
        KeyBinding::new("cmd-right", End, Some(CONTEXT)),
        KeyBinding::new("end", End, Some(CONTEXT)),
        KeyBinding::new("ctrl-e", End, Some(CONTEXT)),
        KeyBinding::new("shift-left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("shift-right", SelectRight, Some(CONTEXT)),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some(CONTEXT)),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-left", SelectHome, Some(CONTEXT)),
        KeyBinding::new("shift-home", SelectHome, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-right", SelectEnd, Some(CONTEXT)),
        KeyBinding::new("shift-end", SelectEnd, Some(CONTEXT)),
        KeyBinding::new("cmd-a", SelectAll, Some(CONTEXT)),
        KeyBinding::new("cmd-c", Copy, Some(CONTEXT)),
        KeyBinding::new("cmd-x", Cut, Some(CONTEXT)),
        KeyBinding::new("cmd-v", Paste, Some(CONTEXT)),
        KeyBinding::new("cmd-z", Undo, Some(CONTEXT)),
        KeyBinding::new("cmd-shift-z", Redo, Some(CONTEXT)),
        KeyBinding::new("enter", Submit, Some(CONTEXT)),
        KeyBinding::new("cmd-enter", Submit, Some(CONTEXT)),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some(CONTEXT)),
        KeyBinding::new("up", MoveUp, Some(CONTEXT)),
        KeyBinding::new("down", MoveDown, Some(CONTEXT)),
        KeyBinding::new("tab", FieldTab, Some(CONTEXT)),
    ];
    cx.bind_keys(bindings);
}

/// What a field reports to its owner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextFieldEvent {
    /// The text changed through typing, composing, pasting, cutting, deleting or undo. Not after
    /// [`TextField::set_value`].
    Change,
    /// Enter or Cmd+Enter.
    Submit,
    /// The field lost focus.
    Blur,
}

/// Where a key moves the cursor.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

#[derive(Clone, PartialEq, Eq, Debug)]
struct Snapshot {
    text: String,
    selection: Range<usize>,
    reversed: bool,
}

/// How many undo steps a field keeps.
const HISTORY: usize = 100;

/// The text of a field with its selection, composition and undo history. Offsets are bytes at
/// character boundaries.
#[derive(Default, Debug)]
pub struct Buffer {
    text: String,
    selection: Range<usize>,
    /// The cursor is the selection's start, not its end.
    reversed: bool,
    /// The text an input method is composing.
    marked: Option<Range<usize>>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Where the last typed character ended. The next one at that spot joins its undo step.
    typing_end: Option<usize>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Words, spaces and punctuation each select as a run on a double click.
fn class(c: char) -> u8 {
    if is_word(c) {
        0
    } else if c.is_whitespace() {
        1
    } else {
        2
    }
}

impl Buffer {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }

    pub fn marked(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    pub fn cursor(&self) -> usize {
        if self.reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }

    /// Text without history, the cursor at its end.
    pub fn with_text(text: &str) -> Self {
        Buffer {
            text: text.to_owned(),
            selection: text.len()..text.len(),
            ..Buffer::default()
        }
    }

    pub fn previous_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .rev()
            .find_map(|(index, _)| (index < offset).then_some(index))
            .unwrap_or(0)
    }

    pub fn next_boundary(&self, offset: usize) -> usize {
        self.text
            .grapheme_indices(true)
            .find_map(|(index, _)| (index > offset).then_some(index))
            .unwrap_or(self.text.len())
    }

    /// The start of the word before `offset`, skipping separators first.
    pub fn word_start(&self, offset: usize) -> usize {
        self.text[..offset]
            .trim_end_matches(|c| !is_word(c))
            .trim_end_matches(is_word)
            .len()
    }

    /// The end of the word after `offset`, skipping separators first.
    pub fn word_end(&self, offset: usize) -> usize {
        let rest = self.text[offset..]
            .trim_start_matches(|c| !is_word(c))
            .trim_start_matches(is_word);
        self.text.len() - rest.len()
    }

    /// The run of word characters, spaces or punctuation under `offset`, for a double click.
    pub fn run_at(&self, offset: usize) -> Range<usize> {
        let under = self.text[offset..]
            .chars()
            .next()
            .or_else(|| self.text[..offset].chars().next_back());
        let Some(under) = under else {
            return offset..offset;
        };
        let kind = class(under);
        let start = self.text[..offset]
            .trim_end_matches(|c| class(c) == kind)
            .len();
        let end = self.text.len()
            - self.text[offset..]
                .trim_start_matches(|c| class(c) == kind)
                .len();
        start..end
    }

    fn target(&self, step: Step) -> usize {
        let cursor = self.cursor();
        match step {
            Step::Left => self.previous_boundary(cursor),
            Step::Right => self.next_boundary(cursor),
            Step::WordLeft => self.word_start(cursor),
            Step::WordRight => self.word_end(cursor),
            Step::Start => 0,
            Step::End => self.text.len(),
        }
    }

    pub fn move_to(&mut self, offset: usize) {
        self.selection = offset..offset;
        self.reversed = false;
        self.typing_end = None;
    }

    /// Moves the end of the selection that follows the cursor to `offset`.
    pub fn select_to(&mut self, offset: usize) {
        if self.reversed {
            self.selection.start = offset;
        } else {
            self.selection.end = offset;
        }
        if self.selection.end < self.selection.start {
            self.reversed = !self.reversed;
            self.selection = self.selection.end..self.selection.start;
        }
        self.typing_end = None;
    }

    pub fn select_range(&mut self, range: Range<usize>) {
        self.selection = range;
        self.reversed = false;
        self.typing_end = None;
    }

    /// Moves the cursor, or extends the selection to where it would go. Left and Right collapse
    /// a selection to its edge instead of moving.
    pub fn step(&mut self, step: Step, extend: bool) {
        if extend {
            self.select_to(self.target(step));
        } else if !self.selection.is_empty() && step == Step::Left {
            self.move_to(self.selection.start);
        } else if !self.selection.is_empty() && step == Step::Right {
            self.move_to(self.selection.end);
        } else {
            self.move_to(self.target(step));
        }
    }

    /// Deletes the selection, or the text up to where `step` would move the cursor. `false` when
    /// there was nothing to delete.
    pub fn delete(&mut self, step: Step) -> bool {
        let range = if self.selection.is_empty() {
            let target = self.target(step);
            target.min(self.cursor())..target.max(self.cursor())
        } else {
            self.selection.clone()
        };
        if range.is_empty() {
            return false;
        }
        self.replace(range, "");
        true
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.selection.clone()]
    }

    /// Replaces the composed text, else the selection, with `text`.
    pub fn insert(&mut self, text: &str) {
        let range = self.marked.clone().unwrap_or(self.selection.clone());
        self.replace(range, text);
    }

    /// Replaces `range` with `text` and puts the cursor after it. Typed characters in a row make
    /// one undo step, and so does a whole composition.
    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        let typed =
            range.is_empty() && text.chars().count() == 1 && !text.contains(char::is_whitespace);
        let continues = typed && self.typing_end == Some(range.start);
        if !continues && self.marked.is_none() {
            self.record();
        }
        self.text.replace_range(range.clone(), text);
        let end = range.start + text.len();
        self.selection = end..end;
        self.reversed = false;
        self.marked = None;
        self.typing_end = typed.then_some(end);
    }

    /// Replaces `range` with composed `text` that stays marked. `selected` is the selection
    /// inside it, relative to its start.
    pub fn replace_marked(
        &mut self,
        range: Range<usize>,
        text: &str,
        selected: Option<Range<usize>>,
    ) {
        if self.marked.is_none() {
            self.record();
        }
        self.text.replace_range(range.clone(), text);
        self.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        let end = range.start + text.len();
        self.selection = selected
            .map(|selected| {
                range.start + selected.start.min(text.len())
                    ..range.start + selected.end.min(text.len())
            })
            .unwrap_or(end..end);
        self.reversed = false;
        self.typing_end = None;
    }

    pub fn unmark(&mut self) {
        self.marked = None;
    }

    /// Sets the text as a single undo step, the cursor at its end. `false` when it is the same.
    pub fn set_text(&mut self, text: &str) -> bool {
        if self.text == text {
            return false;
        }
        self.replace(0..self.text.len(), text);
        self.typing_end = None;
        true
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            selection: self.selection.clone(),
            reversed: self.reversed,
        }
    }

    fn record(&mut self) {
        if self.undo.len() == HISTORY {
            self.undo.remove(0);
        }
        self.undo.push(self.snapshot());
        self.redo.clear();
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.selection = snapshot.selection;
        self.reversed = snapshot.reversed;
        self.marked = None;
        self.typing_end = None;
    }

    /// `false` when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.snapshot());
        self.restore(previous);
        true
    }

    /// `false` when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.snapshot());
        self.restore(next);
        true
    }

    fn utf16_of(&self, offset: usize) -> usize {
        self.text[..offset].encode_utf16().count()
    }

    fn offset_of_utf16(&self, offset: usize) -> usize {
        let mut utf16 = 0;
        for (index, c) in self.text.char_indices() {
            if utf16 >= offset {
                return index;
            }
            utf16 += c.len_utf16();
        }
        self.text.len()
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.utf16_of(range.start)..self.utf16_of(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_of_utf16(range.start)..self.offset_of_utf16(range.end)
    }
}

/// A line of text for a field: tabs and line breaks become spaces, other control characters go.
fn single_line(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect()
}

/// A single-line text field as a gpui view.
pub struct TextField {
    focus: FocusHandle,
    buffer: Buffer,
    placeholder: SharedString,
    bordered: bool,
    height: Pixels,
    layout: Option<ShapedLine>,
    bounds: Option<Bounds<Pixels>>,
    /// How far the text is scrolled to the left, to keep the cursor in view.
    scroll: Pixels,
    selecting: bool,
    _blur: Subscription,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The line the text is drawn on.
const LINE_HEIGHT: Pixels = px(20.);

impl TextField {
    pub fn new(placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_stop(true);
        let blur = cx.on_blur(&focus, window, |_, _, cx| cx.emit(TextFieldEvent::Blur));
        TextField {
            focus,
            buffer: Buffer::default(),
            placeholder: placeholder.into(),
            bordered: false,
            height: px(30.),
            layout: None,
            bounds: None,
            scroll: px(0.),
            selecting: false,
            _blur: blur,
        }
    }

    /// Starts with `text`, the cursor after it and nothing to undo.
    pub fn with_value(mut self, text: impl AsRef<str>) -> Self {
        self.buffer = Buffer::with_text(&single_line(text.as_ref()));
        self
    }

    /// Draws a box with a border around the field, which the accent colors while it has focus.
    pub fn bordered(mut self) -> Self {
        self.bordered = true;
        self
    }

    pub fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    /// Replaces the text from outside, the cursor after it. Reports no change, the caller knows.
    pub fn set_value(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        if self.buffer.set_text(&single_line(text)) {
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    fn selection_moved(&mut self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn edited(&mut self, window: &Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.emit(TextFieldEvent::Change);
        cx.notify();
    }

    fn step(&mut self, step: Step, extend: bool, window: &Window, cx: &mut Context<Self>) {
        self.buffer.step(step, extend);
        self.selection_moved(window, cx);
    }

    fn delete(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.delete(step) {
            self.edited(window, cx);
        } else {
            window.play_system_bell();
        }
    }

    fn insert(&mut self, text: &str, window: &Window, cx: &mut Context<Self>) {
        self.buffer.insert(&single_line(text));
        self.edited(window, cx);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if !self.buffer.selection().is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.buffer.selected_text().to_owned(),
            ));
        }
    }

    fn cut(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.buffer.selection().is_empty() {
            self.copy(cx);
            self.insert("", window, cx);
        }
    }

    fn paste(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.insert(&text, window, cx);
        }
    }

    fn undo(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.buffer.undo() {
            self.edited(window, cx);
        }
    }

    fn redo(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.buffer.redo() {
            self.edited(window, cx);
        }
    }

    /// The byte offset of the character nearest to a window position.
    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let (Some(bounds), Some(line)) = (self.bounds, &self.layout) else {
            return 0;
        };
        if self.buffer.text().is_empty() || line.text != self.buffer.text() {
            return self.buffer.text().len();
        }
        line.closest_index_for_x(position.x - bounds.left() + self.scroll)
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.selecting = true;
        let offset = self.offset_at(event.position);
        match event.click_count {
            1 if event.modifiers.shift => self.buffer.select_to(offset),
            1 => self.buffer.move_to(offset),
            2 => self.buffer.select_range(self.buffer.run_at(offset)),
            _ => self.buffer.select_range(0..self.buffer.text().len()),
        }
        self.selection_moved(window, cx);
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.buffer.range_from_utf16(&range);
        actual.replace(self.buffer.range_to_utf16(&range));
        Some(self.buffer.text()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.buffer.range_to_utf16(&self.buffer.selection()),
            reversed: self.buffer.cursor() == self.buffer.selection().start
                && !self.buffer.selection().is_empty(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buffer
            .marked()
            .map(|range| self.buffer.range_to_utf16(&range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.unmark();
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.buffer.range_from_utf16(&range))
            .or_else(|| self.buffer.marked())
            .unwrap_or_else(|| self.buffer.selection());
        self.buffer.replace(range, &single_line(text));
        self.edited(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|range| self.buffer.range_from_utf16(&range))
            .or_else(|| self.buffer.marked())
            .unwrap_or_else(|| self.buffer.selection());
        let text = single_line(text);
        let selected = selected.map(|selected| {
            let start = text
                .char_indices()
                .scan(0, |utf16, (index, c)| {
                    let at = (*utf16, index);
                    *utf16 += c.len_utf16();
                    Some(at)
                })
                .collect::<Vec<_>>();
            let to_byte = |offset: usize| {
                start
                    .iter()
                    .find(|(utf16, _)| *utf16 >= offset)
                    .map_or(text.len(), |(_, index)| *index)
            };
            to_byte(selected.start)..to_byte(selected.end)
        });
        self.buffer.replace_marked(range, &text, selected);
        self.edited(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let line = self.layout.as_ref()?;
        if line.text != self.buffer.text() {
            return None;
        }
        let range = self.buffer.range_from_utf16(&range);
        Some(Bounds::from_corners(
            point(
                bounds.left() + line.x_for_index(range.start) - self.scroll,
                bounds.top(),
            ),
            point(
                bounds.left() + line.x_for_index(range.end) - self.scroll,
                bounds.bottom(),
            ),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.bounds?;
        let line = self.layout.as_ref()?;
        if line.text != self.buffer.text() {
            return None;
        }
        let local = bounds.localize(&position)?;
        let offset = line.closest_index_for_x(local.x + self.scroll);
        Some(self.buffer.utf16_of(offset))
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        let focused = self.focus.is_focused(window);
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .flex()
            .items_center()
            .w_full()
            .h(self.height)
            .px(px(10.))
            .line_height(LINE_HEIGHT)
            .text_size(TEXT_BASE)
            .text_color(colors.text)
            .when(self.bordered, |field| {
                let (fill, border) = match colors.mode {
                    Mode::Dark => (rgba(0xffffff09), rgb(0x2f2f2f)),
                    Mode::Light => (colors.canvas, rgb(0xe5e5e5)),
                };
                let mut ring = colors.accent.fill;
                ring.a = 0.45;
                field
                    .relative()
                    .bg(fill)
                    .rounded(RADIUS)
                    .border_1()
                    .border_color(if focused { colors.accent.fill } else { border })
                    .when(focused, |field| {
                        field.child(
                            div()
                                .absolute()
                                .top(px(-4.))
                                .right(px(-4.))
                                .bottom(px(-4.))
                                .left(px(-4.))
                                .rounded(RADIUS + px(3.))
                                .border_3()
                                .border_color(ring),
                        )
                    })
            })
            .on_action(
                cx.listener(|this, _: &Backspace, window, cx| this.delete(Step::Left, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Delete, window, cx| this.delete(Step::Right, window, cx)),
            )
            .on_action(cx.listener(|this, _: &DeleteWordBack, window, cx| {
                this.delete(Step::WordLeft, window, cx)
            }))
            .on_action(cx.listener(|this, _: &DeleteWordForward, window, cx| {
                this.delete(Step::WordRight, window, cx)
            }))
            .on_action(cx.listener(|this, _: &DeleteToStart, window, cx| {
                this.delete(Step::Start, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &Left, window, cx| this.step(Step::Left, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Right, window, cx| {
                    this.step(Step::Right, false, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &WordLeft, window, cx| {
                this.step(Step::WordLeft, false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &WordRight, window, cx| {
                this.step(Step::WordRight, false, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &Home, window, cx| this.step(Step::Start, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &End, window, cx| this.step(Step::End, false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &MoveUp, window, cx| {
                    this.step(Step::Start, false, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &MoveDown, window, cx| {
                    this.step(Step::End, false, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &SelectLeft, window, cx| {
                this.step(Step::Left, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectRight, window, cx| {
                this.step(Step::Right, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectWordLeft, window, cx| {
                this.step(Step::WordLeft, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectWordRight, window, cx| {
                this.step(Step::WordRight, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectHome, window, cx| {
                this.step(Step::Start, true, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &SelectEnd, window, cx| {
                    this.step(Step::End, true, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
                this.buffer.select_range(0..this.buffer.text().len());
                this.selection_moved(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &Cut, window, cx| this.cut(window, cx)))
            .on_action(cx.listener(|this, _: &Paste, window, cx| this.paste(window, cx)))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo(window, cx)))
            .on_action(cx.listener(|_, _: &Submit, _, cx| cx.emit(TextFieldEvent::Submit)))
            .on_action(cx.listener(|_, _: &FieldTab, _, _| {}))
            .on_action(
                cx.listener(|_, _: &ShowCharacterPalette, window, _| {
                    window.show_character_palette()
                }),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .child(TextElement { field: cx.entity() })
    }
}

/// Draws the text, the selection and the caret, and hands the input handler to the platform.
struct TextElement {
    field: Entity<TextField>,
}

struct Prepaint {
    line: ShapedLine,
    scroll: Pixels,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
}

impl gpui::Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = LINE_HEIGHT.into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let colors = theme::palette(cx);
        let field = self.field.read(cx);
        let buffer = &field.buffer;
        let style = window.text_style();
        let empty = buffer.text().is_empty() && buffer.marked().is_none();
        let (text, color): (SharedString, Hsla) = if empty {
            (field.placeholder.clone(), colors.muted.into())
        } else {
            (buffer.text().to_owned().into(), style.color)
        };
        let run = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match buffer.marked().filter(|_| !empty) {
            Some(marked) => [
                TextRun {
                    len: marked.start,
                    ..run.clone()
                },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(color),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    ..run.clone()
                },
                TextRun {
                    len: text.len() - marked.end,
                    ..run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect(),
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(text, font_size, &runs, None);

        let caret_width = px(1.5);
        let cursor_x = line.x_for_index(if empty { 0 } else { buffer.cursor() });
        let mut scroll = field.scroll;
        if empty || line.width + caret_width <= bounds.size.width {
            scroll = px(0.);
        } else {
            if cursor_x < scroll {
                scroll = cursor_x;
            }
            if cursor_x + caret_width > scroll + bounds.size.width {
                scroll = cursor_x + caret_width - bounds.size.width;
            }
            scroll = scroll.min(line.width + caret_width - bounds.size.width);
        }

        let selection = buffer.selection();
        let (selection, caret) = if selection.is_empty() {
            let caret = fill(
                Bounds::new(
                    point(bounds.left() + cursor_x - scroll, bounds.top()),
                    size(caret_width, bounds.size.height),
                ),
                style.color,
            );
            (None, Some(caret))
        } else {
            let mut tint = colors.accent.fill;
            tint.a = 0.3;
            let quad = fill(
                Bounds::from_corners(
                    point(
                        bounds.left() + line.x_for_index(selection.start) - scroll,
                        bounds.top(),
                    ),
                    point(
                        bounds.left() + line.x_for_index(selection.end) - scroll,
                        bounds.bottom(),
                    ),
                ),
                tint,
            );
            (Some(quad), None)
        };
        Prepaint {
            line,
            scroll,
            selection,
            caret,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.field.clone()),
            cx,
        );
        let selecting = self.field.read(cx).selecting;
        if selecting {
            let field = self.field.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, _, window, cx| {
                field.update(cx, |field, cx| {
                    if field.selecting {
                        let offset = field.offset_at(event.position);
                        field.buffer.select_to(offset);
                        field.selection_moved(window, cx);
                    }
                });
            });
            let field = self.field.clone();
            window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                field.update(cx, |field, _| field.selecting = false);
            });
        }
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepaint.selection.take() {
                window.paint_quad(selection);
            }
            let origin = point(bounds.left() - prepaint.scroll, bounds.top());
            prepaint
                .line
                .paint(origin, LINE_HEIGHT, TextAlign::Left, None, window, cx)
                .expect("the line paints");
            if focus.is_focused(window)
                && let Some(caret) = prepaint.caret.take()
            {
                window.paint_quad(caret);
            }
        });
        let line = prepaint.line.clone();
        let scroll = prepaint.scroll;
        self.field.update(cx, |field, _| {
            field.layout = Some(line);
            field.bounds = Some(bounds);
            field.scroll = scroll;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> Buffer {
        let mut buffer = Buffer::default();
        for c in text.chars() {
            buffer.insert(&c.to_string());
        }
        buffer
    }

    #[test]
    fn word_moves_stop_at_slashes_and_skip_separators() {
        let buffer = Buffer::with_text("~/Library/Caches  x");
        assert_eq!(buffer.word_start(buffer.text().len()), 18);
        assert_eq!(buffer.word_start(18), 10);
        assert_eq!(buffer.word_end(0), 9);
        assert_eq!(buffer.word_end(9), 16);
    }

    #[test]
    fn a_double_click_selects_the_run_under_it() {
        let buffer = Buffer::with_text("one two/three");
        assert_eq!(buffer.run_at(5), 4..7);
        assert_eq!(buffer.run_at(3), 3..4);
        assert_eq!(buffer.run_at(13), 8..13);
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut buffer = Buffer::with_text("hello world");
        buffer.select_range(0..5);
        buffer.insert("bye");
        assert_eq!(buffer.text(), "bye world");
        assert_eq!(buffer.selection(), 3..3);
    }

    #[test]
    fn left_collapses_a_selection_and_shift_extends_it_past_the_anchor() {
        let mut buffer = Buffer::with_text("abcdef");
        buffer.move_to(3);
        buffer.step(Step::Right, true);
        buffer.step(Step::Left, true);
        buffer.step(Step::Left, true);
        assert_eq!(buffer.selection(), 2..3);
        buffer.step(Step::Left, false);
        assert_eq!(buffer.selection(), 2..2);
    }

    #[test]
    fn delete_removes_a_whole_grapheme() {
        let mut buffer = Buffer::with_text("a👨‍👩‍👧b");
        buffer.move_to(buffer.text().len() - 1);
        assert!(buffer.delete(Step::Left));
        assert_eq!(buffer.text(), "ab");
        assert!(!Buffer::default().delete(Step::Left));
    }

    #[test]
    fn undo_and_redo_step_over_typed_runs_and_deletes() {
        let mut buffer = typed("one two");
        buffer.delete(Step::WordLeft);
        assert_eq!(buffer.text(), "one ");
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "one two");
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "one ");
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "one");
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "");
        assert!(!buffer.undo());
        assert!(buffer.redo());
        assert_eq!(buffer.text(), "one");
        buffer.insert("!");
        assert!(!buffer.redo());
    }

    #[test]
    fn a_composition_is_one_undo_step() {
        let mut buffer = Buffer::with_text("a");
        buffer.replace_marked(1..1, "k", None);
        buffer.replace_marked(1..2, "ka", Some(2..2));
        assert_eq!(buffer.marked(), Some(1..3));
        buffer.replace(1..3, "か");
        assert_eq!(buffer.marked(), None);
        assert_eq!(buffer.text(), "aか");
        assert!(buffer.undo());
        assert_eq!(buffer.text(), "a");
    }

    #[test]
    fn utf16_ranges_map_to_byte_ranges() {
        let buffer = Buffer::with_text("a😀b");
        assert_eq!(buffer.range_to_utf16(&(1..5)), 1..3);
        assert_eq!(buffer.range_from_utf16(&(1..3)), 1..5);
        assert_eq!(buffer.range_from_utf16(&(0..9)), 0..6);
    }

    #[test]
    fn pasted_text_becomes_one_line() {
        assert_eq!(single_line("a\nb\tc\u{7}"), "a b c");
    }
}
