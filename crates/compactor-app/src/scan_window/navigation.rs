//! Which folders the columns show and what is selected in each, kept in step with a tree that
//! changes while it is scanned. No gpui, so it is tested on `TreeBuilder` trees and real scans.
//!
//! Column 0 lists the root. The column after the focused one previews the selected folder, as in
//! Finder. Every column lists its folder's children by size, largest first. While a scan runs,
//! new children are appended and sizes change in place; [`Navigator::refresh`] with `resort`
//! puts a column back in order and reports how far each selected row moved, so the view can
//! scroll by the same amount and the row stays under the cursor.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;

use compactor_scan::{EntryId, Kind, SizeMode, State, Tree};

/// A row of a column: an entry of the scan, or the root column's synthetic last row.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Row {
    Entry(EntryId),
    /// The volume's used space the scan can't see. Only on the root column of a volume.
    NotAccountedFor,
}

/// One column: a folder's children in display order and the selected row.
pub struct Column {
    dir: EntryId,
    rows: Vec<EntryId>,
    known: HashSet<EntryId>,
    /// Stamp of `dir`'s direct children when `rows` was last synced, to skip unchanged folders
    /// while deeper subtrees are still scanning.
    children_stamp: u64,
    not_accounted_for: Option<u64>,
    selected: Option<Row>,
    /// Where the selection was, so a removed entry hands it to the row that took its place.
    selected_index: usize,
    /// Only rows whose lowercased name contains this show. Sizes and shares are not affected.
    filter: Option<String>,
}

impl Column {
    fn new(tree: &Tree, dir: EntryId, mode: SizeMode) -> Column {
        let mut column = Column {
            dir,
            rows: Vec::new(),
            known: HashSet::new(),
            children_stamp: 0,
            not_accounted_for: None,
            selected: None,
            selected_index: 0,
            filter: None,
        };
        column.resort(tree, mode);
        column
    }

    /// The folder this column lists.
    pub fn dir(&self) -> EntryId {
        self.dir
    }

    /// The listed entries, without the synthetic row.
    pub fn entries(&self) -> &[EntryId] {
        &self.rows
    }

    /// The number of rows, the synthetic one included.
    pub fn len(&self) -> usize {
        self.rows.len() + usize::from(self.shows_not_accounted_for())
    }

    /// The column filter, lowercased.
    pub fn filter(&self) -> Option<&str> {
        self.filter.as_deref()
    }

    fn passes(&self, name: &str) -> bool {
        self.filter
            .as_ref()
            .is_none_or(|filter| name.to_lowercase().contains(filter.as_str()))
    }

    fn passes_entry(&self, tree: &Tree, id: EntryId) -> bool {
        self.filter.is_none()
            || tree
                .entry(id)
                .is_some_and(|entry| self.passes(&entry.name().to_string_lossy()))
    }

    fn shows_not_accounted_for(&self) -> bool {
        self.not_accounted_for.is_some() && self.passes(NOT_ACCOUNTED_FOR)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn row(&self, index: usize) -> Option<Row> {
        match self.rows.get(index) {
            Some(id) => Some(Row::Entry(*id)),
            None => (index == self.rows.len() && self.shows_not_accounted_for())
                .then_some(Row::NotAccountedFor),
        }
    }

    /// The size of the "Not accounted for" row on the root column of a volume, also while a
    /// filter hides the row: shares stay relative to the whole folder.
    pub fn not_accounted_for(&self) -> Option<u64> {
        self.not_accounted_for
    }

    pub fn selected(&self) -> Option<Row> {
        self.selected
    }

    pub fn selected_entry(&self) -> Option<EntryId> {
        match self.selected {
            Some(Row::Entry(id)) => Some(id),
            _ => None,
        }
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected.map(|_| self.selected_index)
    }

    fn select(&mut self, index: usize) {
        self.selected = self.row(index);
        self.selected_index = index;
    }

    fn select_entry(&mut self, id: EntryId) -> bool {
        match self.rows.iter().position(|row| *row == id) {
            Some(index) => {
                self.select(index);
                true
            }
            None => false,
        }
    }

    fn resort(&mut self, tree: &Tree, mode: SizeMode) {
        self.rows = tree.children_by_size(self.dir, mode);
        self.known.clear();
        self.known.extend(self.rows.iter().copied());
        if self.filter.is_some() {
            let rows = std::mem::take(&mut self.rows);
            self.rows = rows
                .into_iter()
                .filter(|id| self.passes_entry(tree, *id))
                .collect();
        }
        self.children_stamp = tree.children_stamp(self.dir);
        self.update_not_accounted_for(tree);
    }

    /// Drops removed entries and appends new children, keeping the current order.
    fn sync(&mut self, tree: &Tree) {
        let before = self.rows.len();
        self.rows.retain(|id| tree.entry(*id).is_some());
        let removed = self.rows.len() != before;
        if removed {
            self.known.retain(|id| tree.entry(*id).is_some());
        }
        let stamp = tree.children_stamp(self.dir);
        if removed || stamp != self.children_stamp {
            for child in tree.children(self.dir) {
                if self.known.insert(child) && self.passes_entry(tree, child) {
                    self.rows.push(child);
                }
            }
            self.children_stamp = stamp;
        }
        self.update_not_accounted_for(tree);
    }

    fn update_not_accounted_for(&mut self, tree: &Tree) {
        self.not_accounted_for = if self.dir == tree.root() {
            tree.not_accounted_for()
        } else {
            None
        };
    }

    /// Finds the selected row again after the rows changed. Returns `false` when it is gone.
    fn reindex(&mut self) -> bool {
        let index = match self.selected {
            None => return true,
            Some(Row::Entry(id)) => self.rows.iter().position(|row| *row == id),
            Some(Row::NotAccountedFor) => self.shows_not_accounted_for().then_some(self.rows.len()),
        };
        match index {
            Some(index) => {
                self.selected_index = index;
                true
            }
            None => false,
        }
    }
}

/// The synthetic row's name, which the column filter matches like any other.
pub const NOT_ACCOUNTED_FOR: &str = "Not accounted for";

/// Whether an entry opens in a column of its own: a readable folder on the scanned volume.
pub fn opens(tree: &Tree, id: EntryId) -> bool {
    tree.entry(id)
        .is_some_and(|entry| entry.kind() == Kind::Directory && entry.state() == State::Ok)
}

/// A selected row that moved within its column after a re-sort.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shift {
    pub column: usize,
    pub from: usize,
    pub to: usize,
}

/// The names of the selections from the root down, held while a rescan replaces entries.
struct Held {
    names: Vec<OsString>,
    active: usize,
}

/// The columns of a scan window and the focused one.
pub struct Navigator {
    columns: Vec<Column>,
    active: usize,
    mode: SizeMode,
    /// The last selected child of every folder the user selected in, to restore on return.
    remembered: HashMap<EntryId, EntryId>,
    held: Option<Held>,
    /// Folders whose columns keep their order, see [`Navigator::keep_order`].
    kept: Vec<EntryId>,
    /// Until the user moves, the selection follows the largest entry of the root column.
    moved: bool,
}

impl Navigator {
    /// The root column with its largest entry selected.
    pub fn new(tree: &Tree, mode: SizeMode) -> Navigator {
        let mut navigator = Navigator {
            columns: vec![Column::new(tree, tree.root(), mode)],
            active: 0,
            mode,
            remembered: HashMap::new(),
            held: None,
            kept: Vec::new(),
            moved: false,
        };
        if !navigator.columns[0].is_empty() {
            navigator.columns[0].select(0);
        }
        navigator.sync_preview(tree);
        navigator
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// The index of the focused column.
    pub fn active(&self) -> usize {
        self.active
    }

    pub fn active_column(&self) -> &Column {
        &self.columns[self.active]
    }

    pub fn mode(&self) -> SizeMode {
        self.mode
    }

    /// The selected row of the focused column.
    pub fn selected(&self) -> Option<Row> {
        self.active_column().selected()
    }

    pub fn selected_entry(&self) -> Option<EntryId> {
        self.active_column().selected_entry()
    }

    /// The selected row of every column, the preview column included.
    pub fn selection_path(&self) -> Vec<Option<Row>> {
        self.columns.iter().map(Column::selected).collect()
    }

    /// Selects a row of a column and focuses that column. The index is clamped.
    pub fn select(&mut self, tree: &Tree, column: usize, index: usize) -> bool {
        let Some(target) = self.columns.get_mut(column) else {
            return false;
        };
        if target.is_empty() {
            return false;
        }
        let index = index.min(target.len() - 1);
        let changed = target.selected() != target.row(index) || self.active != column;
        target.select(index);
        if let Some(id) = target.selected_entry() {
            self.remembered.insert(target.dir, id);
        }
        self.active = column;
        self.held = None;
        self.moved = true;
        self.sync_preview(tree);
        changed
    }

    /// Moves the selection of the focused column by `delta` rows, stopping at the ends.
    pub fn move_by(&mut self, tree: &Tree, delta: isize) -> bool {
        let column = self.active_column();
        let index = match column.selected_index() {
            Some(index) => index.saturating_add_signed(delta),
            None if delta < 0 => column.len().saturating_sub(1),
            None => 0,
        };
        self.select(tree, self.active, index)
    }

    /// Focuses the preview column, selecting the row remembered there or its largest.
    pub fn open(&mut self, tree: &Tree) -> bool {
        let next = self.active + 1;
        let Some(column) = self.columns.get(next) else {
            return false;
        };
        if column.is_empty() {
            return false;
        }
        let index = column.selected_index().unwrap_or(0);
        self.select(tree, next, index)
    }

    /// Focuses the parent column. The folder left stays as its preview.
    pub fn back(&mut self) -> bool {
        if self.active == 0 {
            return false;
        }
        self.active -= 1;
        self.columns.truncate(self.active + 2);
        self.held = None;
        self.moved = true;
        true
    }

    /// Opens the columns down to `id` and selects it. `false` when the entry is gone.
    pub fn navigate_to(&mut self, tree: &Tree, id: EntryId) -> bool {
        let Some(entry) = tree.entry(id) else {
            return false;
        };
        let mut chain = vec![id];
        let mut parent = entry.parent();
        while let Some(dir) = parent {
            chain.push(dir);
            parent = tree.entry(dir).and_then(|entry| entry.parent());
        }
        chain.reverse();
        self.held = None;
        self.moved = true;
        if chain.len() == 1 {
            // The root itself: the root column with its selection as it is.
            self.columns.truncate(1);
            self.active = 0;
            self.sync_preview(tree);
            return true;
        }
        let mut columns = Vec::with_capacity(chain.len());
        for pair in chain.windows(2) {
            let mut column = Column::new(tree, pair[0], self.mode);
            if !column.select_entry(pair[1]) {
                return false;
            }
            self.remembered.insert(pair[0], pair[1]);
            columns.push(column);
        }
        self.active = columns.len() - 1;
        self.columns = columns;
        self.sync_preview(tree);
        true
    }

    /// Narrows the focused column to the rows whose name contains `filter`, ignoring case. An
    /// empty filter or `None` shows every row again. The selection stays when its row still
    /// shows, otherwise the row the user last chose there when it shows, otherwise the first.
    pub fn set_filter(&mut self, tree: &Tree, filter: Option<&str>) {
        let filter = filter
            .filter(|filter| !filter.is_empty())
            .map(str::to_lowercase);
        let mode = self.mode;
        let column = &mut self.columns[self.active];
        if column.filter == filter {
            return;
        }
        column.filter = filter;
        column.resort(tree, mode);
        let kept = (column.selected.is_some() && column.reindex())
            || self
                .remembered
                .get(&column.dir)
                .is_some_and(|id| column.select_entry(*id));
        if !kept {
            if column.is_empty() {
                column.selected = None;
            } else {
                column.select(0);
            }
        }
        self.held = None;
        self.moved = true;
        self.sync_preview(tree);
    }

    /// Switches the size mode and re-sorts every column.
    pub fn set_mode(&mut self, tree: &Tree, mode: SizeMode) -> Vec<Shift> {
        self.mode = mode;
        self.refresh(tree, true)
    }

    /// Catches up with a changed tree: drops removed entries, appends new ones and, with
    /// `resort`, sorts every column again. Columns whose folder is gone close.
    pub fn refresh(&mut self, tree: &Tree, resort: bool) -> Vec<Shift> {
        let mut shifts = Vec::new();
        let follow_top = resort && !self.moved;
        let mut index = 0;
        while index < self.columns.len() {
            let dir = self.columns[index].dir;
            let parent_selects_it =
                index == 0 || self.columns[index - 1].selected_entry() == Some(dir);
            if tree.entry(dir).is_none() || !parent_selects_it {
                self.columns.truncate(index);
                break;
            }
            let held = self.held.is_some();
            let column = &mut self.columns[index];
            let before = column.selected.map(|row| (row, column.selected_index));
            if resort && !self.kept.contains(&dir) {
                column.resort(tree, self.mode);
            } else {
                column.sync(tree);
            }
            if !column.reindex() {
                // While a rescan runs, the row comes back under its name; until then nothing is
                // selected, so the columns don't jump to a neighbour and back.
                if held || column.is_empty() {
                    column.selected = None;
                } else {
                    column.select(column.selected_index.min(column.len() - 1));
                }
            }
            if index == 0 && follow_top && !column.is_empty() {
                column.select(0);
            }
            if let Some((row, from)) = before
                && column.selected == Some(row)
                && column.selected_index != from
            {
                shifts.push(Shift {
                    column: index,
                    from,
                    to: column.selected_index,
                });
            }
            index += 1;
        }
        self.active = self.active.min(self.columns.len() - 1);
        self.restore_held(tree);
        self.sync_preview(tree);
        shifts
    }

    /// Names the folders whose columns keep their order through the next refreshes, whatever
    /// the sizes say, until this is called again.
    pub fn keep_order(&mut self, dirs: Vec<EntryId>) {
        self.kept = dirs;
    }

    /// Remembers the selections by name before a rescan replaces the entries below them.
    pub fn hold_place(&mut self, tree: &Tree) {
        let names = self.columns[..=self.active]
            .iter()
            .map_while(|column| column.selected_entry())
            .filter_map(|id| tree.entry(id).map(|entry| entry.name().to_owned()))
            .collect();
        self.held = Some(Held {
            names,
            active: self.active,
        });
    }

    /// Ends [`Navigator::hold_place`] once the rescans finished. A selection that didn't come
    /// back goes to the row that took its place.
    pub fn release_place(&mut self, tree: &Tree) {
        if self.held.take().is_none() {
            return;
        }
        let column = &mut self.columns[self.active];
        if column.selected.is_none() && !column.is_empty() {
            column.select(column.selected_index.min(column.len() - 1));
        }
        self.sync_preview(tree);
    }

    /// Selects the held names again as their entries reappear.
    fn restore_held(&mut self, tree: &Tree) {
        let Some(held) = self.held.take() else {
            return;
        };
        let mut restored = 0;
        for (index, name) in held.names.iter().enumerate() {
            let Some(column) = self.columns.get_mut(index) else {
                break;
            };
            let current = column
                .selected_entry()
                .and_then(|id| tree.entry(id))
                .map(|entry| entry.name());
            if current != Some(name.as_os_str()) {
                let found = column
                    .rows
                    .iter()
                    .position(|id| tree.entry(*id).is_some_and(|entry| entry.name() == name));
                let Some(row) = found else {
                    break;
                };
                column.select(row);
                self.columns.truncate(index + 1);
                self.active = index;
                self.sync_preview(tree);
            }
            restored = index + 1;
        }
        if restored > 0 {
            self.active = held.active.min(restored - 1);
            self.columns.truncate(self.active + 2);
            self.sync_preview(tree);
        }
        self.held = Some(held);
    }

    /// Makes the column after the focused one preview its selected folder, and drops the rest.
    fn sync_preview(&mut self, tree: &Tree) {
        let want = self
            .active_column()
            .selected_entry()
            .filter(|id| opens(tree, *id));
        let next = self.active + 1;
        if let (Some(column), Some(dir)) = (self.columns.get(next), want)
            && column.dir == dir
        {
            self.columns.truncate(next + 1);
            return;
        }
        self.columns.truncate(next);
        if let Some(dir) = want {
            let mut column = Column::new(tree, dir, self.mode);
            if let Some(child) = self.remembered.get(&dir) {
                column.select_entry(*child);
            }
            self.columns.push(column);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::time::Duration;

    use compactor_scan::{Event, Outcome, Scan, ScanOptions, TreeBuilder, Volume};

    use super::*;

    fn name(tree: &Tree, row: Option<Row>) -> String {
        match row {
            Some(Row::Entry(id)) => tree.entry(id).unwrap().name().to_string_lossy().into(),
            Some(Row::NotAccountedFor) => "<not accounted for>".into(),
            None => "<none>".into(),
        }
    }

    fn names(tree: &Tree, column: &Column) -> Vec<String> {
        (0..column.len())
            .map(|index| name(tree, column.row(index)))
            .collect()
    }

    fn dirs(tree: &Tree, navigator: &Navigator) -> Vec<String> {
        navigator
            .columns()
            .iter()
            .map(|column| tree.path(column.dir()).unwrap().display().to_string())
            .collect()
    }

    fn sample() -> Tree {
        TreeBuilder::new("/r")
            .file("big/a", 500, 10)
            .file("big/b", 300, 20)
            .file("big/deep/c", 100, 30)
            .file("small/d", 50, 900)
            .file("tiny", 10, 1)
            .blocked("locked")
            .build()
    }

    #[test]
    fn starts_on_the_largest_entry_with_its_folder_previewed() {
        let tree = sample();
        let navigator = Navigator::new(&tree, SizeMode::Disk);
        assert_eq!(
            names(&tree, &navigator.columns()[0]),
            ["big", "small", "tiny", "locked"]
        );
        assert_eq!(name(&tree, navigator.selected()), "big");
        assert_eq!(dirs(&tree, &navigator), ["/r", "/r/big"]);
        assert_eq!(names(&tree, &navigator.columns()[1]), ["a", "b", "deep"]);
        assert_eq!(navigator.columns()[1].selected(), None);
    }

    #[test]
    fn the_selection_follows_the_largest_entry_until_the_user_moves() {
        let partial = TreeBuilder::new("/r")
            .file("a", 10, 10)
            .file("b", 5, 5)
            .build();
        let grown = TreeBuilder::new("/r")
            .file("a", 10, 10)
            .file("b", 5, 5)
            .file("c", 50, 50)
            .build();
        let mut nav = Navigator::new(&partial, SizeMode::Disk);
        assert_eq!(name(&partial, nav.selected()), "a");
        nav.refresh(&grown, false);
        assert_eq!(names(&grown, nav.active_column()), ["a", "b", "c"]);
        assert_eq!(name(&grown, nav.selected()), "a");
        assert_eq!(nav.refresh(&grown, true), [], "nothing to scroll");
        assert_eq!(name(&grown, nav.selected()), "c");

        let mut nav = Navigator::new(&partial, SizeMode::Disk);
        nav.move_by(&partial, 1);
        nav.move_by(&partial, -1);
        nav.refresh(&grown, true);
        assert_eq!(name(&grown, nav.selected()), "a", "the user chose it");
    }

    #[test]
    fn moves_opens_and_goes_back_remembering_each_folder() {
        let tree = sample();
        let mut nav = Navigator::new(&tree, SizeMode::Disk);
        assert!(!nav.move_by(&tree, -1), "already at the top");
        assert!(nav.open(&tree));
        assert_eq!(nav.active(), 1);
        assert_eq!(name(&tree, nav.selected()), "a");
        assert!(nav.move_by(&tree, 2));
        assert_eq!(name(&tree, nav.selected()), "deep");
        assert_eq!(dirs(&tree, &nav), ["/r", "/r/big", "/r/big/deep"]);
        assert!(!nav.move_by(&tree, 1), "already at the bottom");

        assert!(nav.back());
        assert_eq!(name(&tree, nav.selected()), "big");
        assert_eq!(dirs(&tree, &nav), ["/r", "/r/big"]);
        assert!(nav.move_by(&tree, 1));
        assert_eq!(dirs(&tree, &nav), ["/r", "/r/small"]);
        assert!(nav.move_by(&tree, -1));
        assert!(nav.open(&tree));
        assert_eq!(name(&tree, nav.selected()), "deep", "remembered in big");
        assert!(nav.back());
        assert!(!nav.back());
    }

    #[test]
    fn files_and_blocked_folders_do_not_open() {
        let tree = sample();
        let mut nav = Navigator::new(&tree, SizeMode::Disk);
        nav.move_by(&tree, 2);
        assert_eq!(name(&tree, nav.selected()), "tiny");
        assert_eq!(nav.columns().len(), 1);
        assert!(!nav.open(&tree));
        nav.move_by(&tree, 1);
        assert_eq!(name(&tree, nav.selected()), "locked");
        assert!(!nav.open(&tree));
    }

    #[test]
    fn switching_the_size_mode_re_sorts_and_keeps_the_selection() {
        let tree = sample();
        let mut nav = Navigator::new(&tree, SizeMode::Disk);
        nav.open(&tree);
        nav.move_by(&tree, 2);
        assert_eq!(name(&tree, nav.selected()), "deep");
        let shifts = nav.set_mode(&tree, SizeMode::Logical);
        assert_eq!(
            names(&tree, &nav.columns()[0]),
            ["small", "big", "tiny", "locked"]
        );
        assert_eq!(names(&tree, &nav.columns()[1]), ["deep", "b", "a"]);
        assert_eq!(name(&tree, nav.selected()), "deep");
        assert_eq!(
            shifts,
            [
                Shift {
                    column: 0,
                    from: 0,
                    to: 1
                },
                Shift {
                    column: 1,
                    from: 2,
                    to: 0
                }
            ]
        );
    }

    #[test]
    fn navigates_to_an_entry_opening_every_column_down_to_it() {
        let tree = sample();
        let mut nav = Navigator::new(&tree, SizeMode::Disk);
        let deep = nav.columns()[1].entries()[2];
        let c = tree.children(deep).next().unwrap();
        assert!(nav.navigate_to(&tree, c));
        assert_eq!(dirs(&tree, &nav), ["/r", "/r/big", "/r/big/deep"]);
        assert_eq!(nav.active(), 2);
        assert_eq!(name(&tree, nav.selected()), "c");
        assert_eq!(
            nav.selection_path()
                .into_iter()
                .map(|row| name(&tree, row))
                .collect::<Vec<_>>(),
            ["big", "deep", "c"]
        );
        assert!(nav.navigate_to(&tree, tree.root()));
        assert_eq!(nav.active(), 0);
    }

    #[test]
    fn a_filter_narrows_the_focused_column_and_keeps_the_shares() {
        let tree = TreeBuilder::new("/Volumes/Test")
            .file("Big/x", 500, 500)
            .file("bigger", 900, 900)
            .file("small", 100, 100)
            .volume(Volume {
                mount_point: "/Volumes/Test".into(),
                capacity: 10_000,
                used: 4000,
                free: 6000,
                purgeable: None,
            })
            .build();
        let mut nav = Navigator::new(&tree, SizeMode::Disk);
        assert!(nav.move_by(&tree, 1));
        assert_eq!(name(&tree, nav.selected()), "Big");
        nav.set_filter(&tree, Some("BIG"));
        assert_eq!(names(&tree, &nav.columns()[0]), ["bigger", "Big"]);
        assert_eq!(nav.columns()[0].filter(), Some("big"));
        // The selection stays on its row, which moved, and its folder is still previewed.
        assert_eq!(name(&tree, nav.selected()), "Big");
        assert_eq!(dirs(&tree, &nav), ["/Volumes/Test", "/Volumes/Test/Big"]);
        // The hidden row's space still counts for the shares.
        assert_eq!(nav.columns()[0].not_accounted_for(), Some(2500));
        nav.set_filter(&tree, Some("sm"));
        assert_eq!(names(&tree, &nav.columns()[0]), ["small"]);
        assert_eq!(name(&tree, nav.selected()), "small");
        nav.set_filter(&tree, Some("accounted"));
        assert_eq!(nav.selected(), Some(Row::NotAccountedFor));
        nav.set_filter(&tree, Some("zzz"));
        assert!(nav.columns()[0].is_empty());
        assert_eq!(nav.selected(), None);
        // Back to the row last chosen by hand once it shows again.
        nav.set_filter(&tree, Some("big"));
        assert_eq!(name(&tree, nav.selected()), "Big");
        nav.set_filter(&tree, None);
        assert_eq!(
            names(&tree, &nav.columns()[0]),
            ["bigger", "Big", "small", "<not accounted for>"]
        );
    }

    #[test]
    fn a_removed_selection_passes_to_its_neighbour() {
        let mut tree = sample();
        let mut nav = Navigator::new(&tree, SizeMode::Disk);
        nav.open(&tree);
        nav.move_by(&tree, 1);
        let b = nav.selected_entry().unwrap();
        tree.remove(b);
        nav.refresh(&tree, false);
        assert_eq!(names(&tree, nav.active_column()), ["a", "deep"]);
        assert_eq!(name(&tree, nav.selected()), "deep");

        let big = nav.columns()[0].entries()[0];
        tree.remove(big);
        nav.refresh(&tree, false);
        assert_eq!(nav.active(), 0);
        assert_eq!(name(&tree, nav.selected()), "small");
        assert_eq!(dirs(&tree, &nav), ["/r", "/r/small"]);
    }

    #[test]
    fn the_root_of_a_volume_ends_with_the_space_not_accounted_for() {
        let tree = TreeBuilder::new("/Volumes/Test")
            .file("a", 1000, 1000)
            .volume(Volume {
                mount_point: "/Volumes/Test".into(),
                capacity: 10_000,
                used: 4000,
                free: 6000,
                purgeable: None,
            })
            .build();
        let mut nav = Navigator::new(&tree, SizeMode::Disk);
        assert_eq!(nav.columns()[0].not_accounted_for(), Some(3000));
        assert_eq!(
            names(&tree, &nav.columns()[0]),
            ["a", "<not accounted for>"]
        );
        assert!(nav.move_by(&tree, 1));
        assert_eq!(nav.selected(), Some(Row::NotAccountedFor));
        assert_eq!(nav.selected_entry(), None);
        nav.refresh(&tree, true);
        assert_eq!(nav.selected(), Some(Row::NotAccountedFor));
    }

    fn finish(events: &mpsc::Receiver<Event>) {
        loop {
            match events.recv_timeout(Duration::from_secs(30)).unwrap() {
                Event::Done { outcome, .. } => {
                    assert_eq!(outcome, Outcome::Finished);
                    return;
                }
                Event::Progress { .. } => {}
            }
        }
    }

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![7u8; bytes]).unwrap();
    }

    #[test]
    fn a_full_rescan_comes_back_to_the_same_place() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("one/inner/file"), 40_000);
        write(&dir.path().join("one/other"), 10_000);
        write(&dir.path().join("two/file"), 20_000);

        let (sender, events) = mpsc::channel();
        let (mut scan, _) = Scan::start(dir.path(), ScanOptions::default(), move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
        finish(&events);
        let mut nav = Navigator::new(&scan.read(), SizeMode::Disk);
        {
            let tree = scan.read();
            nav.open(&tree);
            assert_eq!(name(&tree, nav.selected()), "inner");
            nav.open(&tree);
            assert_eq!(name(&tree, nav.selected()), "file");
            nav.hold_place(&tree);
        }

        write(&dir.path().join("one/inner/huge"), 200_000);
        let root = scan.read().root();
        scan.rescan(root);
        finish(&events);
        let tree = scan.read();
        nav.refresh(&tree, false);
        assert_eq!(nav.active(), 2);
        assert_eq!(name(&tree, nav.selected()), "file");
        nav.release_place(&tree);
        nav.refresh(&tree, true);
        assert_eq!(names(&tree, nav.active_column()), ["huge", "file"]);
        assert_eq!(name(&tree, nav.selected()), "file");
        assert_eq!(
            dirs(&tree, &nav)[2],
            format!("{}/one/inner", dir.path().display())
        );
    }
}
