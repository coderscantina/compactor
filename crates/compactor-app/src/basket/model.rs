//! What is marked, without any view: items by path, the rules of covering, the totals.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use compactor_scan::{EntryId, Kind, SizeMode, Sizes, State, Tree};

/// Where a mark came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkOrigin {
    /// Space on a row.
    User,
    /// The reclaimable lens of milestone 05. Its items default to a permanent delete.
    Lens,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Destination {
    Trash,
    Permanent,
}

/// One marked entry.
#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    /// The entry in the current tree. `None` while a rescan replaces the entries around it.
    pub id: Option<EntryId>,
    pub sizes: Sizes,
    pub folder: bool,
    pub origin: MarkOrigin,
    /// Deleted for good unless the user changes it, set for items from the lens.
    pub default_permanent: bool,
}

/// What a mark request did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Marked {
    /// Marked, taking the place of this many marked items inside it.
    Added {
        absorbed: usize,
    },
    Unmarked,
    AlreadyMarked,
    /// A marked folder already holds it.
    Covered,
    /// The scan root, a mount point or a removed entry.
    NotMarkable,
}

/// The marked items of one window. Items never overlap: a marked folder covers its contents.
#[derive(Default)]
pub struct Basket {
    items: Vec<Item>,
    ids: HashSet<EntryId>,
    permanent: bool,
}

impl Basket {
    /// The items, largest first in the mode of the last [`Basket::sync`].
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The sum of the items' sizes. Exact, because no item holds another.
    pub fn total(&self, mode: SizeMode) -> u64 {
        self.items.iter().map(|item| item.sizes.get(mode)).sum()
    }

    pub fn is_marked(&self, id: EntryId) -> bool {
        self.ids.contains(&id)
    }

    /// Whether `path` is a marked item or inside one.
    pub fn holds(&self, path: &Path) -> bool {
        self.items.iter().any(|item| path.starts_with(&item.path))
    }

    /// Whether the whole basket is switched to a permanent delete.
    pub fn permanent(&self) -> bool {
        self.permanent
    }

    pub fn set_permanent(&mut self, permanent: bool) {
        self.permanent = permanent;
    }

    pub fn destination(&self, item: &Item) -> Destination {
        if self.permanent || item.default_permanent {
            Destination::Permanent
        } else {
            Destination::Trash
        }
    }

    /// Whether Space on the entry would mark or unmark it: it is marked, or it is neither the
    /// root, another volume nor inside a marked folder.
    pub fn toggles(&self, tree: &Tree, id: EntryId) -> bool {
        if self.is_marked(id) {
            return true;
        }
        let Some(entry) = tree.entry(id) else {
            return false;
        };
        id != tree.root()
            && entry.state() != State::OtherVolume
            && tree.path(id).is_some_and(|path| !self.holds(&path))
    }

    /// Space marks or unmarks an entry.
    pub fn toggle(&mut self, tree: &Tree, id: EntryId) -> Marked {
        match self.mark(tree, id, MarkOrigin::User) {
            Marked::AlreadyMarked => {
                let path = tree.path(id).expect("a marked entry has a path");
                self.unmark(&path);
                Marked::Unmarked
            }
            marked => marked,
        }
    }

    /// Marks an entry. Marked items inside it give way to it; inside a marked folder it can't be
    /// marked.
    pub fn mark(&mut self, tree: &Tree, id: EntryId, origin: MarkOrigin) -> Marked {
        let Some(entry) = tree.entry(id) else {
            return Marked::NotMarkable;
        };
        if id == tree.root() || entry.state() == State::OtherVolume {
            return Marked::NotMarkable;
        }
        let path = tree.path(id).expect("a live entry has a path");
        if self.items.iter().any(|item| item.path == path) {
            return Marked::AlreadyMarked;
        }
        if self.holds(&path) {
            return Marked::Covered;
        }
        let before = self.items.len();
        self.items.retain(|item| !item.path.starts_with(&path));
        let absorbed = before - self.items.len();
        self.items.push(Item {
            path,
            id: Some(id),
            sizes: entry.sizes(),
            folder: entry.kind() == Kind::Directory,
            origin,
            default_permanent: origin == MarkOrigin::Lens,
        });
        self.reindex();
        Marked::Added { absorbed }
    }

    pub fn unmark(&mut self, path: &Path) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.path != path);
        self.reindex();
        before != self.items.len()
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.reindex();
    }

    /// Catches up with a changed tree: refreshes sizes, finds entries a rescan replaced by their
    /// path and sorts largest first. While `scanning`, an item whose path isn't back yet waits;
    /// after it, the item drops out. Returns whether anything changed.
    pub fn sync(&mut self, tree: &Tree, mode: SizeMode, scanning: bool) -> bool {
        let mut changed = false;
        for item in &mut self.items {
            if item.id.is_none_or(|id| tree.entry(id).is_none()) {
                let found = resolve(tree, &item.path);
                changed |= found != item.id;
                item.id = found;
            }
            if let Some(entry) = item.id.and_then(|id| tree.entry(id))
                && entry.sizes() != item.sizes
            {
                item.sizes = entry.sizes();
                changed = true;
            }
        }
        if !scanning {
            let before = self.items.len();
            self.items.retain(|item| item.id.is_some());
            changed |= before != self.items.len();
        }
        let sorted = self.items.is_sorted_by(|a, b| order(a, b, mode).is_le());
        if !sorted {
            self.items.sort_by(|a, b| order(a, b, mode));
            changed = true;
        }
        if changed {
            self.reindex();
        }
        changed
    }

    /// An emptied basket also forgets the switch to a permanent delete, so the next basket starts
    /// with the Trash again.
    fn reindex(&mut self) {
        self.permanent &= !self.items.is_empty();
        self.ids = self.items.iter().filter_map(|item| item.id).collect();
    }
}

fn order(a: &Item, b: &Item, mode: SizeMode) -> std::cmp::Ordering {
    b.sizes
        .get(mode)
        .cmp(&a.sizes.get(mode))
        .then_with(|| a.path.cmp(&b.path))
}

/// Finds the entry at `path` by walking down from the root.
pub fn resolve(tree: &Tree, path: &Path) -> Option<EntryId> {
    let root = tree.path(tree.root())?;
    let mut id = tree.root();
    for part in path.strip_prefix(&root).ok()?.components() {
        id = tree.children(id).find(|child| {
            tree.entry(*child)
                .is_some_and(|entry| entry.name() == part.as_os_str())
        })?;
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use compactor_scan::{Event, Scan, ScanOptions, TreeBuilder};

    use super::*;

    fn sample() -> Tree {
        TreeBuilder::new("/r")
            .file("a/one", 100, 100)
            .file("a/two", 50, 50)
            .file("a/inner/three", 30, 30)
            .file("b", 20, 20)
            .other_volume("mnt")
            .build()
    }

    fn id(tree: &Tree, path: &str) -> EntryId {
        resolve(tree, Path::new(path)).unwrap()
    }

    fn paths(basket: &Basket) -> Vec<&str> {
        basket
            .items()
            .iter()
            .map(|item| item.path.to_str().unwrap())
            .collect()
    }

    #[test]
    fn space_toggles_neither_covered_rows_nor_other_volumes() {
        let tree = sample();
        let mut basket = Basket::default();
        assert!(basket.toggles(&tree, id(&tree, "/r/a/one")));
        assert!(!basket.toggles(&tree, id(&tree, "/r/mnt")));
        basket.toggle(&tree, id(&tree, "/r/a"));
        assert!(basket.toggles(&tree, id(&tree, "/r/a")));
        assert!(!basket.toggles(&tree, id(&tree, "/r/a/one")));
        assert_eq!(basket.toggle(&tree, id(&tree, "/r/a/one")), Marked::Covered);
    }

    #[test]
    fn marking_a_folder_absorbs_the_items_inside_it() {
        let tree = sample();
        let mut basket = Basket::default();
        basket.toggle(&tree, id(&tree, "/r/a/one"));
        basket.toggle(&tree, id(&tree, "/r/a/inner/three"));
        assert_eq!(
            basket.toggle(&tree, id(&tree, "/r/a")),
            Marked::Added { absorbed: 2 }
        );
        assert_eq!(paths(&basket), ["/r/a"]);
        assert!(!basket.is_marked(id(&tree, "/r/a/one")));
    }

    #[test]
    fn entries_inside_a_marked_folder_are_covered() {
        let tree = sample();
        let mut basket = Basket::default();
        basket.toggle(&tree, id(&tree, "/r/a"));
        assert_eq!(
            basket.toggle(&tree, id(&tree, "/r/a/inner/three")),
            Marked::Covered
        );
        assert!(basket.holds(Path::new("/r/a/inner")));
        assert!(!basket.holds(Path::new("/r/b")));
        // A sibling whose name starts the same is not inside.
        assert!(!basket.holds(Path::new("/r/ab")));
        assert_eq!(basket.toggle(&tree, id(&tree, "/r/a")), Marked::Unmarked);
        assert!(basket.is_empty());
    }

    #[test]
    fn the_root_and_mount_points_are_not_markable() {
        let tree = sample();
        let mut basket = Basket::default();
        assert_eq!(basket.toggle(&tree, tree.root()), Marked::NotMarkable);
        assert_eq!(
            basket.toggle(&tree, id(&tree, "/r/mnt")),
            Marked::NotMarkable
        );
    }

    #[test]
    fn totals_sum_the_items_in_each_mode() {
        let tree = TreeBuilder::new("/r")
            .file("a/one", 4096, 100)
            .file("b", 8192, 7000)
            .file("c", 10, 10)
            .build();
        let mut basket = Basket::default();
        basket.toggle(&tree, id(&tree, "/r/a"));
        basket.toggle(&tree, id(&tree, "/r/b"));
        basket.sync(&tree, SizeMode::Disk, false);
        assert_eq!(basket.total(SizeMode::Disk), 4096 + 8192);
        assert_eq!(basket.total(SizeMode::Logical), 7100);
        assert_eq!(paths(&basket), ["/r/b", "/r/a"]);
    }

    #[test]
    fn lens_items_default_to_permanent_and_the_switch_turns_all() {
        let tree = sample();
        let mut basket = Basket::default();
        basket.mark(&tree, id(&tree, "/r/a"), MarkOrigin::Lens);
        basket.mark(&tree, id(&tree, "/r/b"), MarkOrigin::User);
        let destinations = |basket: &Basket| {
            basket
                .items()
                .iter()
                .map(|item| basket.destination(item))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            destinations(&basket),
            [Destination::Permanent, Destination::Trash]
        );
        basket.set_permanent(true);
        assert_eq!(
            destinations(&basket),
            [Destination::Permanent, Destination::Permanent]
        );
        // An emptied basket starts over with the Trash.
        basket.clear();
        assert!(!basket.permanent());
    }

    #[test]
    fn an_item_whose_entry_is_gone_waits_for_the_scan_then_drops() {
        let mut tree = sample();
        let mut basket = Basket::default();
        basket.toggle(&tree, id(&tree, "/r/a/inner"));
        basket.toggle(&tree, id(&tree, "/r/b"));
        tree.remove(id(&tree, "/r/b"));
        assert!(basket.sync(&tree, SizeMode::Disk, true));
        assert_eq!(paths(&basket), ["/r/a/inner", "/r/b"]);
        assert_eq!(basket.items()[1].id, None);
        assert!(basket.sync(&tree, SizeMode::Disk, false));
        assert_eq!(paths(&basket), ["/r/a/inner"]);
    }

    #[test]
    fn items_find_their_entry_again_after_a_rescan() {
        let dir = tempfile::tempdir().unwrap();
        let write = |path: &str, bytes: usize| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, vec![7u8; bytes]).unwrap();
        };
        write("a/inner/file", 40_000);
        write("b", 10_000);
        let (sender, events) = std::sync::mpsc::channel();
        let (mut scan, _) = Scan::start(dir.path(), ScanOptions::default(), move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
        let finish = || loop {
            if let Event::Done { .. } = events.recv_timeout(Duration::from_secs(30)).unwrap() {
                return;
            }
        };
        finish();
        let mut basket = Basket::default();
        let old = {
            let tree = scan.read();
            let root = tree.path(tree.root()).unwrap();
            let inner = resolve(&tree, &root.join("a/inner")).unwrap();
            basket.toggle(&tree, inner);
            inner
        };

        write("a/inner/more", 100_000);
        let root = scan.read().root();
        scan.rescan(root);
        finish();
        let tree = scan.read();
        assert!(tree.entry(old).is_none(), "a full rescan gives new ids");
        assert!(basket.sync(&tree, SizeMode::Disk, false));
        let item = &basket.items()[0];
        assert_eq!(tree.path(item.id.unwrap()), Some(item.path.clone()));
        assert_eq!(item.sizes.logical, 140_000);
        assert!(basket.is_marked(item.id.unwrap()));
    }
}
