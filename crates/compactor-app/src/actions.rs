//! Every action of the app and the one key map from `docs/design.md`.
//!
//! [`KEY_MAP`] binds the keys, the footer reads its hints from it and the command palette lists
//! every row. A later milestone that implements an action replaces its no-op handler and sets the
//! row's hint, it doesn't add a second table: `hint(keys, label, when)` shows it in the footer,
//! `applies(when)` only tells the palette when it applies. A new row shows in the palette without
//! further changes.
//!
//! Contexts: [`WINDOW`] is the scan window, [`COLUMNS`] the focused columns and [`BASKET`] the
//! focused basket panel. Single letters bind only in the last two, never in a text field.

use std::rc::Rc;

use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, actions};

use crate::reclaimable::{LENS, MarkAllReclaimable, OpenRulesFile, ShowBuiltinRules};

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
    /// When the action applies to the selection, and its footer hint. `None` applies always and
    /// shows no hint.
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
    /// Shown in the footer while `when` holds. `None` keeps the action out of the footer.
    pub footer: Option<Footer>,
}

pub struct Footer {
    /// Key glyphs, such as `↑↓` or `⌘I`.
    pub keys: &'static str,
    pub label: &'static str,
}

/// When a footer hint applies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum When {
    Always,
    /// The selection is a folder that opens in the next column.
    Folder,
    /// The focused column is not the root column.
    Nested,
    /// The selection is an entry of the scan, not the "Not accounted for" row.
    Entry,
    /// The basket holds items.
    Basket,
}

/// What the footer knows about the selection and the focus.
#[derive(Clone, Copy, Default, Debug)]
pub struct Selection {
    pub folder: bool,
    pub nested: bool,
    pub entry: bool,
    pub basket: bool,
    /// The columns have the keyboard. Hints of bindings in [`COLUMNS`] show only then, so a
    /// focused text field hides the single-letter keys.
    pub columns: bool,
}

impl When {
    pub fn holds(self, selection: Selection) -> bool {
        match self {
            When::Always => true,
            When::Folder => selection.folder,
            When::Nested => selection.nested,
            When::Entry => selection.entry,
            When::Basket => selection.basket,
        }
    }
}

fn new<A: Action + Default>() -> Box<dyn Action> {
    Box::new(A::default())
}

const fn hint(keys: &'static str, label: &'static str, when: When) -> Option<Hint> {
    Some(Hint {
        when,
        footer: Some(Footer { keys, label }),
    })
}

/// When an action applies, for an action without a footer hint.
const fn applies(when: When) -> Option<Hint> {
    Some(Hint { when, footer: None })
}

/// The key map, in the order the footer shows its hints.
pub const KEY_MAP: &[Binding] = &[
    Binding {
        action: new::<MoveDown>,
        keys: &["down", "j"],
        context: Some(COLUMNS),
        label: "Move down",
        hint: hint("↑↓", "Move", When::Always),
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
        hint: hint("→", "Open", When::Folder),
    },
    Binding {
        action: new::<BackToParent>,
        keys: &["left", "h"],
        context: Some(COLUMNS),
        label: "Back to parent",
        hint: hint("←", "Back", When::Nested),
    },
    Binding {
        action: new::<ToggleMark>,
        keys: &["space"],
        context: Some(COLUMNS),
        label: "Mark for the basket",
        hint: hint("Space", "Mark", When::Entry),
    },
    Binding {
        action: new::<RescanSelected>,
        keys: &["r"],
        context: Some(COLUMNS),
        label: "Rescan selection",
        hint: hint("R", "Rescan", When::Entry),
    },
    Binding {
        action: new::<ToggleSizeMode>,
        keys: &["cmd-i"],
        context: Some(WINDOW),
        label: "Toggle space on disk and logical size",
        hint: hint("⌘I", "Size mode", When::Always),
    },
    Binding {
        action: new::<CommandPalette>,
        keys: &["cmd-k"],
        context: Some(WINDOW),
        label: "Command palette",
        hint: hint("⌘K", "Commands", When::Always),
    },
    Binding {
        action: new::<FocusBasket>,
        keys: &["b"],
        context: Some(COLUMNS),
        label: "Focus the basket",
        hint: hint("B", "Basket", When::Basket),
    },
    Binding {
        action: new::<FocusBasket>,
        keys: &["b"],
        context: Some(BASKET),
        label: "Focus the columns",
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
        hint: None,
    },
    Binding {
        action: new::<ApplyBasket>,
        keys: &["cmd-enter"],
        context: Some(WINDOW),
        label: "Review and apply the basket",
        hint: hint("⌘↩", "Review", When::Basket),
    },
    Binding {
        action: new::<RescanAll>,
        keys: &["cmd-shift-r"],
        context: Some(WINDOW),
        label: "Rescan the whole window",
        hint: None,
    },
    Binding {
        action: new::<QuickLook>,
        keys: &["y"],
        context: Some(COLUMNS),
        label: "Quick Look",
        hint: hint("Y", "Quick Look", When::Entry),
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
        hint: hint("/", "Filter", When::Always),
    },
    Binding {
        action: new::<FindInScan>,
        keys: &["cmd-f"],
        context: Some(WINDOW),
        label: "Find in the scan",
        hint: hint("⌘F", "Find", When::Always),
    },
    Binding {
        action: new::<GoToPath>,
        keys: &["cmd-shift-g"],
        context: Some(WINDOW),
        label: "Go to path",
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
        action: new::<ReclaimableLens>,
        keys: &["cmd-l"],
        context: Some(WINDOW),
        label: "Reclaimable lens",
        hint: hint("⌘L", "Reclaimable", When::Always),
    },
    // Closes the palette or dialog, then the filter. Milestone 05 adds the lens after them.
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
        action: new::<MarkAllReclaimable>,
        keys: &["cmd-a"],
        context: Some(LENS),
        label: "Mark everything in the lens",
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

/// The footer hints that apply to the selection and the focus, in key map order.
pub fn hints(selection: Selection) -> impl Iterator<Item = &'static Footer> {
    KEY_MAP
        .iter()
        .filter(move |binding| selection.columns || binding.context != Some(COLUMNS))
        .filter_map(|binding| binding.hint.as_ref())
        .filter(move |hint| hint.when.holds(selection))
        .filter_map(|hint| hint.footer.as_ref())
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
    fn footer_hints_follow_the_selection() {
        let labels = |selection| hints(selection).map(|hint| hint.label).collect::<Vec<_>>();
        let columns = Selection {
            columns: true,
            ..Selection::default()
        };
        assert_eq!(
            labels(columns),
            [
                "Move",
                "Size mode",
                "Commands",
                "Filter",
                "Find",
                "Reclaimable"
            ]
        );
        let nested_folder = Selection {
            folder: true,
            nested: true,
            entry: true,
            columns: true,
            ..Selection::default()
        };
        assert_eq!(
            labels(nested_folder),
            [
                "Move",
                "Open",
                "Back",
                "Mark",
                "Rescan",
                "Size mode",
                "Commands",
                "Quick Look",
                "Filter",
                "Find",
                "Reclaimable"
            ]
        );
        let filled = Selection {
            entry: true,
            basket: true,
            columns: true,
            ..Selection::default()
        };
        assert_eq!(
            labels(filled),
            [
                "Move",
                "Mark",
                "Rescan",
                "Size mode",
                "Commands",
                "Basket",
                "Review",
                "Quick Look",
                "Filter",
                "Find",
                "Reclaimable"
            ]
        );
        // A text field has the keyboard: no single-letter keys.
        let field = Selection {
            columns: false,
            ..nested_folder
        };
        assert_eq!(
            labels(field),
            ["Size mode", "Commands", "Find", "Reclaimable"]
        );
    }
}
