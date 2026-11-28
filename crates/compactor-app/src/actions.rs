//! Every action of the app and the one key map from `docs/design.md`.
//!
//! [`KEY_MAP`] binds the keys, the bottom strip reads its hints from it, the keys card shows it
//! and the command palette lists every row. A later milestone that implements an action replaces
//! its no-op handler and sets the row's hint, it doesn't add a second table: `hint(keys, label,
//! when)` shows it in the strip, `applies(when)` only tells the palette when it applies. A new
//! row shows in the palette and the keys card without further changes.
//!
//! The strip shows only the keys that change what happens to the selection (mark, unmark, the
//! basket's own keys), then the keys card and the palette. Moving needs no hint.
//!
//! Contexts: [`WINDOW`] is the scan window, [`COLUMNS`] the focused columns and [`BASKET`] the
//! focused basket panel. Single letters bind only in the last two, never in a text field.

use std::rc::Rc;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};

use crate::access_hint::{GrantFullDiskAccess, HideAccessHint};
use crate::basket::{ClearBasket, OpenTrash, TogglePermanent};
use crate::reclaimable::{
    CycleAgeFilter, LENS, LargestFiles, MarkAllReclaimable, OpenRulesFile, ShowBuiltinRules,
};

actions!(
    compactor,
    [
        MoveUp,
        MoveDown,
        OpenFolder,
        BackToParent,
        ToggleMark,
        QuickLook,
        FilterColumn,
        FindInScan,
        GoToPath,
        CommandPalette,
        ShowKeys,
        WidenColumn,
        NarrowColumn,
        ResetColumnWidths,
        FocusBasket,
        ApplyBasket,
        RescanSelected,
        RescanAll,
        RevealInFinder,
        OpenInTerminal,
        CopyPath,
        CopyColumnSummary,
        ToggleSizeMode,
        ReclaimableLens,
        ShowPicker,
        ChooseFolder,
        Dismiss,
        CloseWindow,
        Quit,
        OpenSettings,
        AboutCompactor,
        ShowDeletionLog,
    ]
);

pub const WINDOW: &str = "ScanWindow";
pub const COLUMNS: &str = "Columns";
pub const BASKET: &str = "Basket";

/// One row of the key map.
pub struct Binding {
    pub action: fn() -> Box<dyn Action>,
    /// The first key is the one the palette shows.
    pub keys: &'static [&'static str],
    /// `None` binds in every window, also when no scan window is open.
    pub context: Option<&'static str>,
    /// The action's name in the palette and the menus.
    pub label: &'static str,
    /// When the action applies to the selection, and its hint in the bottom strip. `None` applies
    /// always and shows no hint.
    pub hint: Option<Hint>,
}

impl Binding {
    /// Whether the action applies to the selection. The palette shows the others disabled.
    pub fn applies(&self, selection: Selection) -> bool {
        self.hint
            .as_ref()
            .is_none_or(|hint| hint.when.holds(selection))
    }
}

pub struct Hint {
    pub when: When,
    /// Shown in the bottom strip while `when` holds. `None` keeps the action out of the strip.
    pub footer: Option<Footer>,
}

pub struct Footer {
    /// Key glyphs, such as `Space` or `⌘K`.
    pub keys: &'static str,
    pub label: &'static str,
    /// The label while the selection is marked, for a key that toggles the mark.
    pub marked: Option<&'static str>,
}

impl Footer {
    /// The label for this selection.
    pub fn label(&self, selection: Selection) -> &'static str {
        match self.marked {
            Some(label) if selection.marked => label,
            _ => self.label,
        }
    }
}

/// When a hint in the bottom strip applies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum When {
    Always,
    /// The selection is a folder that opens in the next column.
    Folder,
    /// The focused column is not the root column.
    Nested,
    /// The selection is an entry of the scan, not the "Not accounted for" row.
    Entry,
    /// Space marks or unmarks the selection: not a row inside a marked folder, not another
    /// volume.
    Markable,
    /// The basket holds items.
    Basket,
    /// The window shows the Full Disk Access hint.
    AccessHint,
}

/// Where the keyboard is. Hints of bindings in [`COLUMNS`] show only while the columns (or the
/// lens, which binds the same keys) have it, and those in [`BASKET`] only while the basket has
/// it, so a focused text field hides the single-letter keys. A basket dialog passes none of the
/// window's keys on, so the strip shows none.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Focus {
    Columns,
    Basket,
    /// A basket dialog is open. Its own keys are on its buttons.
    Dialog,
    /// A text field or nothing.
    #[default]
    Other,
}

/// What the strip and the palette know about the selection and the focus.
#[derive(Clone, Copy, Default, Debug)]
pub struct Selection {
    pub folder: bool,
    pub nested: bool,
    pub entry: bool,
    pub markable: bool,
    /// The selection is in the basket, so Space unmarks it.
    pub marked: bool,
    pub basket: bool,
    pub access_hint: bool,
    pub focus: Focus,
}

impl When {
    pub fn holds(self, selection: Selection) -> bool {
        match self {
            When::Always => true,
            When::Folder => selection.folder,
            When::Nested => selection.nested,
            When::Entry => selection.entry,
            When::Markable => selection.markable,
            When::Basket => selection.basket,
            When::AccessHint => selection.access_hint,
        }
    }
}

fn new<A: Action + Default>() -> Box<dyn Action> {
    Box::new(A::default())
}

const fn hint(keys: &'static str, label: &'static str, when: When) -> Option<Hint> {
    Some(Hint {
        when,
        footer: Some(Footer {
            keys,
            label,
            marked: None,
        }),
    })
}

/// When an action applies, for an action without a hint in the strip.
const fn applies(when: When) -> Option<Hint> {
    Some(Hint { when, footer: None })
}

/// The key map, in the order the strip shows its hints and the keys card lists the keys.
pub const KEY_MAP: &[Binding] = &[
    Binding {
        action: new::<MoveDown>,
        keys: &["down", "j"],
        context: Some(COLUMNS),
        label: "Move down",
        hint: None,
    },
    Binding {
        action: new::<MoveUp>,
        keys: &["up", "k"],
        context: Some(COLUMNS),
        label: "Move up",
        hint: None,
    },
    Binding {
        action: new::<OpenFolder>,
        keys: &["right", "l", "enter"],
        context: Some(COLUMNS),
        label: "Open folder",
        hint: applies(When::Folder),
    },
    Binding {
        action: new::<BackToParent>,
        keys: &["left", "h"],
        context: Some(COLUMNS),
        label: "Back to parent",
        hint: applies(When::Nested),
    },
    Binding {
        action: new::<ToggleMark>,
        keys: &["space"],
        context: Some(COLUMNS),
        label: "Mark for the basket",
        hint: Some(Hint {
            when: When::Markable,
            footer: Some(Footer {
                keys: "Space",
                label: "Mark",
                marked: Some("Unmark"),
            }),
        }),
    },
    Binding {
        action: new::<QuickLook>,
        keys: &["y"],
        context: Some(COLUMNS),
        label: "Quick Look",
        hint: applies(When::Entry),
    },
    Binding {
        action: new::<QuickLook>,
        keys: &["cmd-y"],
        context: Some(WINDOW),
        label: "Quick Look",
        hint: applies(When::Entry),
    },
    Binding {
        action: new::<FilterColumn>,
        keys: &["/"],
        context: Some(COLUMNS),
        label: "Filter the column",
        hint: None,
    },
    Binding {
        action: new::<FindInScan>,
        keys: &["cmd-f"],
        context: Some(WINDOW),
        label: "Find in the scan",
        hint: None,
    },
    Binding {
        action: new::<GoToPath>,
        keys: &["cmd-shift-g"],
        context: Some(WINDOW),
        label: "Go to path",
        hint: None,
    },
    Binding {
        action: new::<FocusBasket>,
        keys: &["b"],
        context: Some(COLUMNS),
        label: "Focus the basket",
        hint: applies(When::Basket),
    },
    Binding {
        action: new::<ApplyBasket>,
        keys: &["cmd-enter"],
        context: Some(WINDOW),
        label: "Review and apply the basket",
        hint: applies(When::Basket),
    },
    // P in the preview; from the palette it switches the basket without opening it.
    Binding {
        action: new::<TogglePermanent>,
        keys: &[],
        context: Some(WINDOW),
        label: "Switch the basket between the Trash and delete for good",
        hint: applies(When::Basket),
    },
    Binding {
        action: new::<ClearBasket>,
        keys: &[],
        context: Some(WINDOW),
        label: "Clear the basket",
        hint: applies(When::Basket),
    },
    Binding {
        action: new::<OpenTrash>,
        keys: &[],
        context: Some(WINDOW),
        label: "Open the Trash",
        hint: None,
    },
    Binding {
        action: new::<RescanSelected>,
        keys: &["r"],
        context: Some(COLUMNS),
        label: "Rescan selection",
        hint: applies(When::Entry),
    },
    Binding {
        action: new::<RescanAll>,
        keys: &["cmd-shift-r"],
        context: Some(WINDOW),
        label: "Rescan the whole window",
        hint: None,
    },
    Binding {
        action: new::<RevealInFinder>,
        keys: &["cmd-r"],
        context: Some(WINDOW),
        label: "Reveal in Finder",
        hint: applies(When::Entry),
    },
    Binding {
        action: new::<OpenInTerminal>,
        keys: &["cmd-t"],
        context: Some(WINDOW),
        label: "Open in terminal",
        hint: applies(When::Entry),
    },
    Binding {
        action: new::<CopyPath>,
        keys: &["cmd-c"],
        context: Some(WINDOW),
        label: "Copy path",
        hint: applies(When::Entry),
    },
    Binding {
        action: new::<CopyColumnSummary>,
        keys: &["cmd-shift-c"],
        context: Some(WINDOW),
        label: "Copy a summary of the column",
        hint: None,
    },
    Binding {
        action: new::<ToggleSizeMode>,
        keys: &["cmd-i"],
        context: Some(WINDOW),
        label: "Toggle space on disk and logical size",
        hint: None,
    },
    Binding {
        action: new::<ReclaimableLens>,
        keys: &["cmd-l"],
        context: Some(WINDOW),
        label: "Reclaimable lens",
        hint: None,
    },
    Binding {
        action: new::<LargestFiles>,
        keys: &["cmd-shift-l"],
        context: Some(WINDOW),
        label: "Largest files",
        hint: None,
    },
    Binding {
        action: new::<WidenColumn>,
        keys: &["cmd-shift-right"],
        context: Some(COLUMNS),
        label: "Widen column",
        hint: None,
    },
    Binding {
        action: new::<NarrowColumn>,
        keys: &["cmd-shift-left"],
        context: Some(COLUMNS),
        label: "Narrow column",
        hint: None,
    },
    Binding {
        action: new::<ResetColumnWidths>,
        keys: &[],
        context: Some(WINDOW),
        label: "Reset column widths",
        hint: None,
    },
    Binding {
        action: new::<MoveDown>,
        keys: &["down", "j"],
        context: Some(BASKET),
        label: "Move down in the basket",
        hint: None,
    },
    Binding {
        action: new::<MoveUp>,
        keys: &["up", "k"],
        context: Some(BASKET),
        label: "Move up in the basket",
        hint: None,
    },
    Binding {
        action: new::<ToggleMark>,
        keys: &["space", "backspace"],
        context: Some(BASKET),
        label: "Unmark",
        hint: hint("Space", "Unmark", When::Always),
    },
    Binding {
        action: new::<FocusBasket>,
        keys: &["b"],
        context: Some(BASKET),
        label: "Focus the columns",
        hint: hint("B", "Columns", When::Always),
    },
    // Bound where a single letter acts, so `?` still types in a text field.
    Binding {
        action: new::<ShowKeys>,
        keys: &["?"],
        context: Some(COLUMNS),
        label: "Keys",
        hint: hint("?", "Keys", When::Always),
    },
    Binding {
        action: new::<ShowKeys>,
        keys: &["?"],
        context: Some(BASKET),
        label: "Keys",
        hint: hint("?", "Keys", When::Always),
    },
    Binding {
        action: new::<CommandPalette>,
        keys: &["cmd-k"],
        context: Some(WINDOW),
        label: "Command palette",
        hint: hint("⌘K", "Commands", When::Always),
    },
    // Closes the keys card, the palette, find or go to path, then the lens, then the filter. See
    // `dismiss`.
    Binding {
        action: new::<Dismiss>,
        keys: &["escape"],
        context: Some(WINDOW),
        label: "Close",
        hint: None,
    },
    Binding {
        action: new::<ShowPicker>,
        keys: &["cmd-n"],
        context: None,
        label: "Show the picker",
        hint: None,
    },
    Binding {
        action: new::<ChooseFolder>,
        keys: &["cmd-o"],
        context: None,
        label: "Choose a folder to scan",
        hint: None,
    },
    Binding {
        action: new::<CloseWindow>,
        keys: &["cmd-w"],
        context: None,
        label: "Close window",
        hint: None,
    },
    Binding {
        action: new::<Quit>,
        keys: &["cmd-q"],
        context: None,
        label: "Quit Compactor",
        hint: None,
    },
    Binding {
        action: new::<OpenSettings>,
        keys: &["cmd-,"],
        context: None,
        label: "Settings",
        hint: None,
    },
    Binding {
        action: new::<ShowDeletionLog>,
        keys: &[],
        context: None,
        label: "Show deletion log",
        hint: None,
    },
    Binding {
        action: new::<AboutCompactor>,
        keys: &[],
        context: None,
        label: "About Compactor",
        hint: None,
    },
    Binding {
        action: new::<MarkAllReclaimable>,
        keys: &["cmd-a"],
        context: Some(LENS),
        label: "Mark everything in the lens",
        hint: None,
    },
    Binding {
        action: new::<CycleAgeFilter>,
        keys: &["a"],
        context: Some(LENS),
        label: "Filter the largest files by age",
        hint: None,
    },
    Binding {
        action: new::<ShowBuiltinRules>,
        keys: &[],
        context: Some(WINDOW),
        label: "Show built-in rules",
        hint: None,
    },
    Binding {
        action: new::<OpenRulesFile>,
        keys: &[],
        context: Some(WINDOW),
        label: "Open rules file",
        hint: None,
    },
    Binding {
        action: new::<GrantFullDiskAccess>,
        keys: &[],
        context: Some(WINDOW),
        label: "Grant Full Disk Access",
        hint: applies(When::AccessHint),
    },
    Binding {
        action: new::<HideAccessHint>,
        keys: &[],
        context: Some(WINDOW),
        label: "Hide the Full Disk Access hint",
        hint: applies(When::AccessHint),
    },
];

/// The key bindings of [`KEY_MAP`].
pub fn key_bindings(cx: &App) -> Vec<KeyBinding> {
    KEY_MAP
        .iter()
        .flat_map(|binding| {
            let predicate = binding.context.map(|context| {
                Rc::new(KeyBindingContextPredicate::parse(context).expect("a context parses"))
            });
            binding.keys.iter().map(move |keys| {
                KeyBinding::load(keys, (binding.action)(), predicate.clone(), false, None, cx)
                    .expect("a key map entry parses")
            })
        })
        .collect()
}

/// Binds the key map. Call once at startup, before the menus are set, so they show the keys.
pub fn bind(cx: &mut App) {
    let bindings = key_bindings(cx);
    cx.bind_keys(bindings);
}

/// A hint of the strip: key glyphs, label and the action a click on it runs.
pub type StripHint = (&'static str, &'static str, fn() -> Box<dyn Action>);

/// The strip's hints that apply to the selection and the focus, in key map order.
pub fn hints(selection: Selection) -> impl Iterator<Item = StripHint> {
    KEY_MAP
        .iter()
        .filter(move |_| selection.focus != Focus::Dialog)
        .filter(move |binding| match binding.context {
            Some(COLUMNS) => selection.focus == Focus::Columns,
            Some(BASKET) => selection.focus == Focus::Basket,
            _ => true,
        })
        .filter_map(move |binding| {
            let hint = binding
                .hint
                .as_ref()
                .filter(|hint| hint.when.holds(selection))?;
            let footer = hint.footer.as_ref()?;
            Some((footer.keys, footer.label(selection), binding.action))
        })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn no_two_bindings_share_a_key_in_one_context() {
        let mut seen = HashMap::new();
        for binding in KEY_MAP {
            for keys in binding.keys {
                let action = (binding.action)();
                if let Some(earlier) = seen.insert((binding.context, *keys), action.name()) {
                    panic!(
                        "{keys} in {:?} binds {earlier} and {}",
                        binding.context,
                        action.name()
                    );
                }
            }
        }
    }

    #[test]
    fn strip_hints_act_on_the_selection_only() {
        let labels = |selection| {
            hints(selection)
                .map(|(_, label, _)| label)
                .collect::<Vec<_>>()
        };
        let columns = Selection {
            focus: Focus::Columns,
            ..Selection::default()
        };
        assert_eq!(labels(columns), ["Keys", "Commands"]);
        // No navigation keys, whatever the selection.
        let nested_folder = Selection {
            folder: true,
            nested: true,
            entry: true,
            markable: true,
            focus: Focus::Columns,
            ..Selection::default()
        };
        assert_eq!(labels(nested_folder), ["Mark", "Keys", "Commands"]);
        let marked = Selection {
            marked: true,
            basket: true,
            ..nested_folder
        };
        assert_eq!(labels(marked), ["Unmark", "Keys", "Commands"]);
        // A row inside a marked folder: Space does nothing there.
        let covered = Selection {
            entry: true,
            basket: true,
            focus: Focus::Columns,
            ..Selection::default()
        };
        assert_eq!(labels(covered), ["Keys", "Commands"]);
        let basket = Selection {
            focus: Focus::Basket,
            ..covered
        };
        assert_eq!(labels(basket), ["Unmark", "Columns", "Keys", "Commands"]);
        // A text field has the keyboard: no single-letter keys.
        let field = Selection {
            focus: Focus::Other,
            ..nested_folder
        };
        assert_eq!(labels(field), ["Commands"]);
        // A basket dialog passes no key of the window on.
        let dialog = Selection {
            focus: Focus::Dialog,
            ..nested_folder
        };
        assert!(labels(dialog).is_empty());
    }
}
