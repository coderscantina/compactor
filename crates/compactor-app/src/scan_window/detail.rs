//! The left of the bottom strip: what no row and no header shows, the selection's item count and
//! modified date, of the lens's row while the lens is open. The date is read on demand for the
//! selection only, off the main thread. On "Not accounted for" the strip counts the volume's
//! local snapshots, read once per window with `tmutil listlocalsnapshots`.

use compactor_scan::{EntryId, Kind, State, Tree};
use gpui::{AppContext, Context, Div, ParentElement, SharedString, Styled, Task, div};

use super::{Row, ScanWindow};
use crate::format;
use crate::theme::{Palette, TEXT_SM};
use crate::ui;

/// The modified date of the selected entry, once read.
#[derive(Default)]
pub(super) struct Detail {
    id: Option<EntryId>,
    modified: Option<SharedString>,
    read: Option<Task<()>>,
    /// The count of the volume's local snapshots, once `tmutil` answered.
    snapshots: Option<usize>,
    counting: Option<Task<()>>,
}

/// Starts reading the selection's modified date when the selection changed, and the snapshot
/// count the first time "Not accounted for" is selected.
pub(super) fn request(this: &mut ScanWindow, cx: &mut Context<ScanWindow>) {
    if this.detail.counting.is_none()
        && !this.lens_open()
        && this.selected() == Some(Row::NotAccountedFor)
    {
        count_snapshots(this, cx);
    }
    let selected = this.acting_entry();
    if this.detail.id == selected && (selected.is_none() || this.detail.read.is_some()) {
        return;
    }
    this.detail.id = selected;
    this.detail.modified = None;
    this.detail.read = None;
    let Some(id) = selected else {
        return;
    };
    let Some(path) = this.scan.read().path(id) else {
        return;
    };
    this.detail.read = Some(cx.spawn(async move |this, cx| {
        let modified = cx
            .background_spawn(async move {
                std::fs::symlink_metadata(&path)
                    .and_then(|metadata| metadata.modified())
                    .ok()
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            if this.detail.id == Some(id) {
                this.detail.modified = modified.map(|time| format::date(time).into());
                cx.notify();
            }
        });
    }));
}

/// Counts the local snapshots of the scanned volume off the main thread.
fn count_snapshots(this: &mut ScanWindow, cx: &mut Context<ScanWindow>) {
    let Some(mount) = this
        .scan
        .read()
        .volume()
        .map(|volume| volume.mount_point.clone())
    else {
        return;
    };
    this.detail.counting = Some(cx.spawn(async move |this, cx| {
        let count = cx
            .background_spawn(async move {
                let output = std::process::Command::new("/usr/bin/tmutil")
                    .arg("listlocalsnapshots")
                    .arg(&mount)
                    .output()
                    .ok()?;
                output
                    .status
                    .success()
                    .then(|| snapshot_count(&String::from_utf8_lossy(&output.stdout)))
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.detail.snapshots = count;
            cx.notify();
        });
    }));
}

/// The snapshots in `tmutil listlocalsnapshots` output. Its heading has spaces; each snapshot is
/// one bare reverse-DNS name. Time Machine's and other backup apps' count, Apple's other
/// `com.apple.` snapshots, such as for a software update, don't.
fn snapshot_count(output: &str) -> usize {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.contains([' ', ':']) && line.contains('.'))
        .filter(|line| {
            !line.starts_with("com.apple.") || line.starts_with("com.apple.TimeMachine.")
        })
        .count()
}

/// What only the selection has and no row shows, as one quiet sentence: its item count and
/// modified date, or on "Not accounted for" what it holds. No size and no path: the row and the
/// breadcrumb carry those.
pub(super) fn render(this: &ScanWindow, tree: &Tree, palette: &Palette) -> Div {
    let line = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(TEXT_SM)
        .text_color(palette.muted)
        .font_features(ui::tabular());
    let selected = if this.lens_open() {
        this.lens_selected().map(Row::Entry)
    } else {
        this.selected()
    };
    match selected {
        Some(Row::Entry(id)) => {
            let Some(entry) = tree.entry(id) else {
                return line;
            };
            let items = (entry.kind() == Kind::Directory && entry.state() == State::Ok)
                .then(|| format::items(entry.items()));
            let modified = this
                .detail
                .modified
                .as_ref()
                .map(|date| format!("modified {}", date.replace(", ", " at ")));
            let sentence = match (items, modified) {
                (Some(items), Some(modified)) => format!("{items}, {modified}"),
                (Some(items), None) => items,
                (None, Some(modified)) => capitalize(&modified),
                (None, None) => String::new(),
            };
            line.child(sentence)
        }
        Some(Row::NotAccountedFor) => line.child(match this.detail.snapshots {
            Some(0) => {
                "Used space the scan can't see, such as blocked folders. No local snapshots.".into()
            }
            Some(1) => "Used space the scan can't see: 1 local snapshot and blocked folders".into(),
            Some(n) => {
                format!("Used space the scan can't see: {n} local snapshots and blocked folders")
            }
            None => {
                "Used space the scan can't see: local snapshots and blocked folders".to_string()
            }
        }),
        None => line,
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_backup_snapshots_count() {
        let output = "Snapshots for disk /:\n\
            com.apple.TimeMachine.2026-11-25-101010.local\n\
            com.apple.TimeMachine.2026-11-26-091500.local\n\
            com.apple.os.update-0123456789ABCDEF\n\
            com.synology.ActiveBackup.2026-11-24\n";
        assert_eq!(snapshot_count(output), 3);
        assert_eq!(snapshot_count("Snapshots for disk /:\n"), 0);
    }
}
