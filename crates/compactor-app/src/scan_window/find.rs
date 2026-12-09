//! Fuzzy find across the whole scan (Cmd+F): results by match quality, then size, each with its
//! parent folder and size. Enter opens the columns down to the result.
//!
//! The window never searches the tree itself. Opening find copies the names into a [`Snapshot`],
//! a few thousand entries per step on the main thread so the read lock is held briefly, as the
//! scanner's locking rule asks. Each keystroke cancels the running search and starts a new one
//! on a background thread over the snapshot. While a scan runs the snapshot is taken again every
//! second, so new entries become findable.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::text_field::TextField;
use compactor_scan::{EntryId, SizeMode, Tree};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Pixels, ScrollStrategy, StatefulInteractiveElement, Styled, Subscription, Task,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder, px, uniform_list,
};

use super::ScanWindow;
use super::overlay::{self, Kind, Overlay};
use crate::actions::FindInScan;
use crate::format;
use crate::fuzzy::Matcher;
use crate::material;
use crate::theme::{self, Palette as Colors, ROW_HEIGHT, TEXT_SM};
use crate::ui;

/// The most results the list shows.
pub const LIMIT: usize = 200;
/// Entries copied per step of a snapshot, with the read lock held.
const STEP: usize = 20_000;
/// How often the snapshot is taken again while a scan runs.
const REFRESH: Duration = Duration::from_secs(1);

/// Entries per chunk in [`Snapshot::entries`]: 16,384 * 12 bytes = 192 KiB per chunk, avoiding
/// multi-MB `Vec` doubling reallocations during snapshot construction.
const ENTRY_CHUNK_SHIFT: usize = 14;
const ENTRY_CHUNK_LEN: usize = 1 << ENTRY_CHUNK_SHIFT;
const ENTRY_CHUNK_MASK: usize = ENTRY_CHUNK_LEN - 1;
/// Sentinel in [`SnapshotEntry::size`] for entries of `u32::MAX` bytes or more, stored in
/// [`Snapshot::big_sizes`].
const BIG_SIZE: u32 = u32::MAX;

/// 12 bytes per entry (down from 20): slot index (generation stored once on [`Snapshot`]),
/// distinct-name index, and 32-bit size (overflowing to [`Snapshot::big_sizes`] at 4 GiB).
#[derive(Clone, Copy)]
struct SnapshotEntry {
    slot: u32,
    name_of: u32,
    size: u32,
}

/// The entries of a scan with their names and sizes, for searching off the main thread. Each
/// distinct name is kept and matched once: on `~/Development` 1.7 million entries share about a
/// third as many names.
pub struct Snapshot {
    /// The distinct names, one after another.
    names: String,
    /// Where each distinct name ends in `names`.
    ends: Vec<u32>,
    /// Any non-root id from this scan generation, used to reconstruct `EntryId` for results.
    template: Option<EntryId>,
    /// Chunked entries, 12 bytes each, avoiding large `Vec` doubling spikes.
    entries: Vec<Vec<SnapshotEntry>>,
    len: usize,
    /// Exact sizes for the few entries of `BIG_SIZE` bytes or more, keyed by snapshot index.
    big_sizes: HashMap<u32, u64>,
}

impl Snapshot {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn name(&self, index: usize) -> &str {
        let start = index.checked_sub(1).map_or(0, |before| self.ends[before]) as usize;
        &self.names[start..self.ends[index] as usize]
    }

    #[inline]
    fn entry(&self, index: usize) -> SnapshotEntry {
        self.entries[index >> ENTRY_CHUNK_SHIFT][index & ENTRY_CHUNK_MASK]
    }

    #[inline]
    fn size_of(&self, index: usize, entry: SnapshotEntry) -> u64 {
        if entry.size == BIG_SIZE {
            self.big_sizes[&(index as u32)]
        } else {
            u64::from(entry.size)
        }
    }
}

/// Copies a tree into a [`Snapshot`] in steps, depth first, every entry but the root.
pub struct SnapshotBuilder {
    snapshot: Snapshot,
    /// The index of each name copied so far, by the tree's name key.
    copied: HashMap<u32, u32>,
    stack: Vec<EntryId>,
    mode: SizeMode,
}

impl SnapshotBuilder {
    pub fn new(tree: &Tree, mode: SizeMode) -> SnapshotBuilder {
        SnapshotBuilder {
            snapshot: Snapshot {
                names: String::new(),
                ends: Vec::new(),
                template: None,
                entries: Vec::new(),
                len: 0,
                big_sizes: HashMap::new(),
            },
            copied: HashMap::new(),
            stack: tree.children(tree.root()).collect(),
            mode,
        }
    }

    /// Copies up to `limit` entries. `true` once every entry is copied. Entries removed between
    /// steps are skipped.
    pub fn step(&mut self, tree: &Tree, limit: usize) -> bool {
        for _ in 0..limit {
            let Some(id) = self.stack.pop() else {
                return true;
            };
            let Some(entry) = tree.entry(id) else {
                continue;
            };
            let snapshot = &mut self.snapshot;
            snapshot.template.get_or_insert(id);
            let name = *self.copied.entry(entry.name_key()).or_insert_with(|| {
                snapshot.names.push_str(&entry.name().to_string_lossy());
                snapshot.ends.push(snapshot.names.len() as u32);
                snapshot.ends.len() as u32 - 1
            });
            let raw_size = entry.size(self.mode);
            let packed_size = if raw_size < u64::from(BIG_SIZE) {
                raw_size as u32
            } else {
                snapshot.big_sizes.insert(snapshot.len as u32, raw_size);
                BIG_SIZE
            };
            if snapshot
                .entries
                .last()
                .is_none_or(|chunk| chunk.len() == ENTRY_CHUNK_LEN)
            {
                let cap = if snapshot.entries.is_empty() {
                    0
                } else {
                    ENTRY_CHUNK_LEN
                };
                snapshot.entries.push(Vec::with_capacity(cap));
            }
            let chunk = snapshot.entries.last_mut().expect("chunk exists");
            if chunk.len() == chunk.capacity() && chunk.capacity() < ENTRY_CHUNK_LEN {
                let grow = (chunk.capacity() * 2).clamp(256, ENTRY_CHUNK_LEN);
                chunk.reserve_exact(grow - chunk.len());
            }
            chunk.push(SnapshotEntry {
                slot: id.slot(),
                name_of: name,
                size: packed_size,
            });
            snapshot.len += 1;
            self.stack.extend(tree.children(id));
        }
        self.stack.is_empty()
    }

    /// The snapshot, without the room its vectors grew beyond their contents.
    pub fn finish(self) -> Snapshot {
        let mut snapshot = self.snapshot;
        snapshot.names.shrink_to_fit();
        snapshot.ends.shrink_to_fit();
        if let Some(last) = snapshot.entries.last_mut() {
            last.shrink_to_fit();
        }
        snapshot.entries.shrink_to_fit();
        snapshot
    }
}

/// No match, in the scores of the distinct names.
const MISS: i32 = i32::MIN;

/// The best [`LIMIT`] matches of `query`, by score then size, and how many matched in all.
/// `None` when cancelled. Scores each distinct name once, then picks the entries with a matching
/// name, both split across the machine's cores.
pub fn search(
    snapshot: &Snapshot,
    query: &str,
    cancelled: &AtomicBool,
) -> Option<(Vec<EntryId>, usize)> {
    let Some(template) = snapshot.template else {
        return Some((Vec::new(), 0));
    };
    let name_count = snapshot.ends.len();
    let mut scores = vec![MISS; name_count];
    if name_count <= 4096 {
        let mut matcher = Matcher::new(query);
        for (index, slot) in scores.iter_mut().enumerate() {
            if let Some(score) = matcher.score(snapshot.name(index)) {
                *slot = score;
            }
        }
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
    } else {
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let chunk = name_count.div_ceil(threads).max(4096);
        let aborted = std::thread::scope(|scope| {
            let workers: Vec<_> = scores
                .chunks_mut(chunk)
                .enumerate()
                .map(|(part, slice)| {
                    let base = part * chunk;
                    scope.spawn(move || {
                        let mut matcher = Matcher::new(query);
                        for (offset, block) in slice.chunks_mut(16_384).enumerate() {
                            if cancelled.load(Ordering::Relaxed) {
                                return true;
                            }
                            let start = base + offset * 16_384;
                            for (i, slot) in block.iter_mut().enumerate() {
                                if let Some(score) = matcher.score(snapshot.name(start + i)) {
                                    *slot = score;
                                }
                            }
                        }
                        false
                    })
                })
                .collect();
            workers
                .into_iter()
                .any(|worker| worker.join().expect("a search thread doesn't panic"))
        });
        if aborted {
            return None;
        }
    }
    let parts = in_parts(snapshot.len(), cancelled, |range| {
        let mut hits = Vec::new();
        let mut total = 0;
        for index in range {
            let entry = snapshot.entry(index);
            let score = scores[entry.name_of as usize];
            if score != MISS {
                hits.push((score, snapshot.size_of(index, entry), entry.slot));
                total += 1;
                // Keeps memory flat for a query that matches nearly everything.
                if hits.len() >= 8 * LIMIT {
                    best(&mut hits);
                }
            }
        }
        best(&mut hits);
        (hits, total)
    })?;
    let mut hits = Vec::new();
    let mut total = 0;
    for (part, count) in parts {
        hits.extend(part);
        total += count;
    }
    best(&mut hits);
    let ids = hits
        .into_iter()
        .map(|(_, _, slot)| template.with_slot(slot))
        .collect();
    Some((ids, total))
}

/// Runs `work` over `0..len` split across the machine's cores, in parts of at least 4,096, and
/// returns each part's result in order. `None` when cancelled, which is checked between blocks.
fn in_parts<T: Send>(
    len: usize,
    cancelled: &AtomicBool,
    work: impl Fn(std::ops::Range<usize>) -> T + Sync,
) -> Option<Vec<T>> {
    const BLOCK: usize = 16_384;
    let threads = std::thread::available_parallelism().map_or(4, usize::from);
    let chunk = len.div_ceil(threads).max(4096);
    let work = &work;
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..len)
            .step_by(chunk)
            .map(|start| {
                let end = (start + chunk).min(len);
                scope.spawn(move || {
                    let mut parts = Vec::new();
                    for block in (start..end).step_by(BLOCK) {
                        if cancelled.load(Ordering::Relaxed) {
                            return None;
                        }
                        parts.push(work(block..(block + BLOCK).min(end)));
                    }
                    Some(parts)
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|worker| worker.join().expect("a search thread doesn't panic"))
            .collect::<Option<Vec<Vec<T>>>>()
            .map(|parts| parts.into_iter().flatten().collect())
    })
}

/// A match: score, size and index in the snapshot.
type Hit = (i32, u64, u32);

/// Keeps the best [`LIMIT`] hits, best first.
fn best(hits: &mut Vec<Hit>) {
    let order = |a: &Hit, b: &Hit| b.0.cmp(&a.0).then(b.1.cmp(&a.1));
    if hits.len() > LIMIT {
        hits.select_nth_unstable_by(LIMIT - 1, order);
        hits.truncate(LIMIT);
    }
    hits.sort_unstable_by(order);
}

pub(super) struct Find {
    pub(super) input: Entity<TextField>,
    snapshot: Option<Arc<Snapshot>>,
    _snapshots: Task<()>,
    search: Option<Task<()>>,
    cancel: Arc<AtomicBool>,
    /// Counts searches, so a late result of an earlier query is dropped.
    generation: u64,
    results: Vec<EntryId>,
    total: usize,
    /// The query the results are for.
    searched: String,
    selected: usize,
    list: UniformListScrollHandle,
    /// When the query last changed, until its results arrive.
    typed: Option<Instant>,
    /// From the last keystroke to its results.
    latency: Option<Duration>,
    /// How long the last snapshot took, and its longest step on the main thread.
    snapshot_time: Option<(Duration, Duration)>,
    _field: Subscription,
}

impl Find {
    pub(super) fn query_changed(&mut self, cx: &mut Context<ScanWindow>) {
        self.typed = Some(Instant::now());
        self.run(cx);
    }

    /// Cancels the running search and searches the snapshot for the field's text.
    fn run(&mut self, cx: &mut Context<ScanWindow>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        self.generation += 1;
        let query = overlay::text(&self.input, cx);
        if query.trim().is_empty() {
            self.search = None;
            self.results.clear();
            self.total = 0;
            self.searched = query;
            self.typed = None;
            return;
        }
        let Some(snapshot) = self.snapshot.clone() else {
            // The snapshot runs the query when it is ready.
            return;
        };
        let cancel = self.cancel.clone();
        let generation = self.generation;
        self.search = Some(cx.spawn(async move |this, cx| {
            let searched = query.clone();
            let found = cx
                .background_spawn(async move { search(&snapshot, &query, &cancel) })
                .await;
            let Some((results, total)) = found else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let Some(find) = this.find_mut() else {
                    return;
                };
                if find.generation != generation {
                    return;
                }
                if find.searched != searched {
                    find.selected = 0;
                    find.list.scroll_to_item(0, ScrollStrategy::Top);
                }
                find.selected = find.selected.min(results.len().saturating_sub(1));
                find.results = results;
                find.total = total;
                find.searched = searched;
                if let Some(typed) = find.typed.take() {
                    find.latency = Some(typed.elapsed());
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn move_by(&mut self, delta: isize) {
        if self.results.is_empty() {
            return;
        }
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.results.len() - 1);
        self.list
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
    }

    fn selected_entry(&self) -> Option<EntryId> {
        self.results.get(self.selected).copied()
    }

    pub(super) fn describe(&self, tree: &Tree, cx: &App) -> String {
        let first = self
            .selected_entry()
            .and_then(|id| tree.path(id))
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        format!(
            " overlay=find query={:?} snapshot={} snapshot_ms={} results={} total={} latency_ms={} selected={first}",
            overlay::text(&self.input, cx),
            self.snapshot.as_ref().map_or(0, |snapshot| snapshot.len()),
            self.snapshot_time
                .map_or_else(String::new, |(total, step)| format!(
                    "{:.0}/step{:.1}",
                    total.as_secs_f64() * 1e3,
                    step.as_secs_f64() * 1e3
                )),
            self.results.len(),
            self.total,
            self.latency.map_or_else(String::new, |latency| format!(
                "{:.1}",
                latency.as_secs_f64() * 1e3
            )),
        )
    }

    pub(super) fn render(
        &self,
        this: &ScanWindow,
        height: Pixels,
        colors: &Colors,
        cx: &mut Context<ScanWindow>,
    ) -> Option<AnyElement> {
        let query = overlay::text(&self.input, cx);
        if query.trim().is_empty() {
            let items = {
                let tree = this.scan.read();
                tree.entry(tree.root()).map_or(0, |root| root.items())
            };
            return Some(
                overlay::note(
                    format!("Find by name among {}", format::items(items)),
                    colors.muted,
                )
                .into_any_element(),
            );
        }
        if self.snapshot.is_none() {
            return Some(overlay::note("Reading names…", colors.muted).into_any_element());
        }
        if self.results.is_empty() {
            let text = if self.searched == query {
                "Nothing matches"
            } else {
                "Searching…"
            };
            return Some(overlay::note(text, colors.muted).into_any_element());
        }
        let entity = cx.entity();
        let list = uniform_list("find-results", self.results.len(), move |range, _, cx| {
            let this = entity.read(cx);
            let Some(find) = this.find() else {
                return Vec::new();
            };
            let colors = theme::palette(cx);
            let mode = this.size_mode();
            let tree = this.scan.read();
            range
                .map(|index| {
                    let Some(entry) = find.results.get(index).and_then(|id| tree.entry(*id)) else {
                        return div().h(ROW_HEIGHT).into_any_element();
                    };
                    let parent = entry
                        .parent()
                        .and_then(|parent| tree.path(parent))
                        .map(|path| path.display().to_string())
                        .unwrap_or_default();
                    let selected = index == find.selected;
                    let name = entry.name().to_string_lossy().into_owned();
                    let icon =
                        material::entry(&name, entry.kind() == compactor_scan::Kind::Directory);
                    let weak = entity.downgrade();
                    div()
                        .id(("result", index))
                        .w_full()
                        .h(ROW_HEIGHT)
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(10.))
                        .rounded(theme::RADIUS)
                        .when(selected, |row| row.bg(colors.selection))
                        .when(!selected, |row| row.hover(|style| style.bg(colors.hover)))
                        .on_click(move |_, window, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                if let Some(find) = this.find_mut() {
                                    find.selected = index;
                                }
                                this.jump_to_find_selection(window, cx);
                            });
                        })
                        // One line: the icon, the name, then its folder, which gives way first.
                        .children(icon.render(&colors))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(if selected { colors.strong } else { colors.text })
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex_shrink(4.)
                                .min_w_0()
                                .text_size(TEXT_SM)
                                .text_color(colors.muted)
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis_start()
                                .child(parent),
                        )
                        .child(ui::row_size(
                            format::size(entry.size(mode)),
                            selected,
                            &colors,
                        ))
                        .into_any_element()
                })
                .collect()
        })
        .track_scroll(&self.list)
        .h((ROW_HEIGHT * self.results.len() as f32 + px(12.)).min(height - px(36.)))
        .p(px(6.));
        let count = if self.total > self.results.len() {
            format!(
                "{} matches, the first {} shown",
                format::count(self.total as u64),
                self.results.len()
            )
        } else if self.total == 1 {
            "1 match".to_string()
        } else {
            format!("{} matches", format::count(self.total as u64))
        };
        Some(
            div()
                .flex()
                .flex_col()
                .child(list)
                .child(
                    overlay::note(count, colors.muted)
                        .py(px(8.))
                        .border_t_1()
                        .border_color(colors.hairline),
                )
                .into_any_element(),
        )
    }
}

impl ScanWindow {
    fn find(&self) -> Option<&Find> {
        match &self.overlay {
            Some(Overlay {
                kind: Kind::Find(find),
                ..
            }) => Some(find),
            _ => None,
        }
    }

    fn find_mut(&mut self) -> Option<&mut Find> {
        match &mut self.overlay {
            Some(Overlay {
                kind: Kind::Find(find),
                ..
            }) => Some(find),
            _ => None,
        }
    }

    pub(super) fn find_in_scan(
        &mut self,
        _: &FindInScan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(find) = self.find() {
            let input = find.input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
            return;
        }
        let (input, field) = overlay::field("Find by name", "", window, cx);
        let find = Find {
            input,
            snapshot: None,
            _snapshots: snapshots(cx),
            search: None,
            cancel: Arc::new(AtomicBool::new(false)),
            generation: 0,
            results: Vec::new(),
            total: 0,
            searched: String::new(),
            selected: 0,
            list: UniformListScrollHandle::new(),
            typed: None,
            latency: None,
            snapshot_time: None,
            _field: field,
        };
        self.open_overlay(Kind::Find(find), window, cx);
    }

    pub(super) fn jump_to_find_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.find().and_then(Find::selected_entry) else {
            return;
        };
        self.close_overlay_to_columns(window, cx);
        self.navigate_to(id, cx);
    }
}

/// Takes the snapshot in steps, runs the current query on it, and takes it again every second
/// while a scan runs. Ends when find closes, as the task is dropped with it.
fn snapshots(cx: &mut Context<ScanWindow>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            let mut builder = None;
            let started = Instant::now();
            let mut longest = Duration::ZERO;
            loop {
                let step = Instant::now();
                let Ok(done) = this.update(cx, |this, _| {
                    let tree = this.scan.read();
                    builder
                        .get_or_insert_with(|| SnapshotBuilder::new(&tree, this.size_mode()))
                        .step(&tree, STEP)
                }) else {
                    return;
                };
                longest = longest.max(step.elapsed());
                if done {
                    break;
                }
                // Lets the window draw a frame between steps.
                cx.background_executor().timer(Duration::ZERO).await;
            }
            let Some(builder) = builder else {
                return;
            };
            let snapshot = Arc::new(builder.finish());
            let Ok(scanning) = this.update(cx, |this, cx| {
                let scanning = this.is_scanning();
                if let Some(find) = this.find_mut() {
                    find.snapshot = Some(snapshot);
                    find.snapshot_time = Some((started.elapsed(), longest));
                    find.run(cx);
                    cx.notify();
                }
                scanning
            }) else {
                return;
            };
            if !scanning {
                return;
            }
            cx.background_executor().timer(REFRESH).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use compactor_scan::TreeBuilder;

    use super::*;

    fn snapshot(tree: &Tree) -> Snapshot {
        let mut builder = SnapshotBuilder::new(tree, SizeMode::Disk);
        // Small steps, as the window takes them.
        while !builder.step(tree, 2) {}
        builder.finish()
    }

    fn names(tree: &Tree, ids: &[EntryId]) -> Vec<String> {
        ids.iter()
            .map(|id| tree.path(*id).unwrap().display().to_string())
            .collect()
    }

    #[test]
    fn ranks_by_match_quality_then_size() {
        let tree = TreeBuilder::new("/r")
            .file("a/node_modules/x", 10, 10)
            .file("b/node_modules/x", 500, 500)
            .file("c/no_demo.txt", 900, 900)
            .file("notes", 5, 5)
            .build();
        let snapshot = snapshot(&tree);
        assert_eq!(snapshot.len(), 9);
        // `node_modules` and `x` come twice and are stored once.
        assert_eq!(snapshot.ends.len(), 7);
        let (ids, total) = search(&snapshot, "node", &AtomicBool::new(false)).unwrap();
        assert_eq!(total, 3);
        assert_eq!(
            names(&tree, &ids),
            ["/r/b/node_modules", "/r/a/node_modules", "/r/c/no_demo.txt"]
        );
    }

    #[test]
    fn keeps_the_best_results_up_to_the_limit() {
        let mut builder = TreeBuilder::new("/r");
        for index in 0..LIMIT + 50 {
            builder = builder.file(format!("file{index}"), index as u64, 1);
        }
        let tree = builder.build();
        let (ids, total) = search(&snapshot(&tree), "file", &AtomicBool::new(false)).unwrap();
        assert_eq!(total, LIMIT + 50);
        assert_eq!(ids.len(), LIMIT);
        let sizes: Vec<u64> = ids
            .iter()
            .map(|id| tree.entry(*id).unwrap().size(SizeMode::Disk))
            .collect();
        assert_eq!(sizes[0], (LIMIT + 49) as u64);
        assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]));
    }

    #[test]
    fn a_cancelled_search_returns_nothing() {
        let tree = TreeBuilder::new("/r").file("a", 1, 1).build();
        assert!(search(&snapshot(&tree), "a", &AtomicBool::new(true)).is_none());
    }

    #[test]
    fn large_sizes_past_32_bits_rank_in_order() {
        let big = 1u64 << 33;
        let tree = TreeBuilder::new("/r")
            .file("a/item", big, big)
            .file("b/item", big + 4096, big + 4096)
            .file("c/item", 4096, 4096)
            .build();
        let (ids, total) = search(&snapshot(&tree), "item", &AtomicBool::new(false)).unwrap();
        assert_eq!(total, 3);
        assert_eq!(names(&tree, &ids), ["/r/b/item", "/r/a/item", "/r/c/item"]);
    }
}
