//! The preview dialog: every item with its destination and the space it frees, the switch to a
//! permanent delete, the second confirm, progress while it applies and the result.
//!
//! Keys while it is open: Enter goes ahead, Esc steps back (cancel, back from the confirm, stop
//! a running apply, close the result), P switches the whole basket to a permanent delete, and in
//! the result T opens the Trash and E deletes what this apply moved there.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, Rgba, SharedString, StatefulInteractiveElement, Styled,
    Task, WeakEntity, Window, div, prelude::FluentBuilder, px, relative, uniform_list,
};
use gpui_component::WindowExt;

use super::apply::{self, Helper, Job, Outcome, Skip};
use super::model::Destination;
use super::panel::BasketPanel;
use super::parts::{self, Tone};
use super::{Cancel, Confirm, DIALOG, Dialogue, EmptyTrash, OpenTrash, TogglePermanent};
#[cfg(feature = "control")]
use crate::control;
use crate::fs_ops::{self, Access};
use crate::scan_window::ScanWindow;
use crate::theme::{self, BASKET_ROW_HEIGHT, Palette, TEXT_SM};
use crate::{format, ui};

/// Where an item goes: the root helper always deletes for good.
fn destination(chosen: Destination, access: Access) -> Destination {
    match access {
        Access::NeedsHelper(_) => Destination::Permanent,
        _ => chosen,
    }
}

/// The dialog's own size for titles.
const TITLE_SIZE: gpui::Pixels = px(17.);

pub struct Preview {
    panel: Entity<BasketPanel>,
    scan_window: WeakEntity<ScanWindow>,
    /// Whether the user can remove each item, read when the preview opened.
    access: HashMap<PathBuf, Access>,
    helper: Option<Helper>,
    stage: Stage,
    focus: FocusHandle,
    _apply: Option<Task<()>>,
}

enum Stage {
    Review,
    /// The second confirm before a permanent delete.
    Confirm,
    Applying(Applying),
    Result(Report),
}

struct Applying {
    jobs: Vec<Job>,
    skipped: Vec<Skip>,
    outcomes: Vec<Option<Outcome>>,
    cancel: Arc<AtomicBool>,
    done: usize,
}

/// What the preview shows before Apply, in the window's size mode.
struct Figures {
    count: usize,
    total: u64,
    /// Freed by permanent deletes.
    now: u64,
    /// Freed once the Trash is emptied too.
    after_trash: u64,
    permanent_count: usize,
    trash_count: usize,
    trash: u64,
    /// Items that need the helper and will be skipped without it.
    helper_count: usize,
    /// Items the helper will remove, after the password prompt.
    password_count: usize,
}

#[derive(Default)]
struct Report {
    trashed: (usize, u64),
    deleted: (usize, u64),
    /// Name and reason.
    failed: Vec<(SharedString, String)>,
    skipped: Vec<(SharedString, String)>,
    stopped: usize,
    /// Helper items kept because the administrator's password wasn't given.
    unauthorized: usize,
    /// Why nothing was tried.
    refused: Option<String>,
    /// Where the trashed items went, with their sizes, for deleting them from the Trash.
    in_trash: Vec<(PathBuf, u64)>,
    /// Asking before deleting them from the Trash.
    confirm_empty: bool,
    emptying: bool,
}

impl Preview {
    pub(super) fn new(
        panel: Entity<BasketPanel>,
        scan_window: WeakEntity<ScanWindow>,
        cx: &mut Context<Self>,
    ) -> Self {
        let access = panel
            .read(cx)
            .basket()
            .items()
            .iter()
            .map(|item| (item.path.clone(), fs_ops::access(&item.path)))
            .collect();
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        Preview {
            panel,
            scan_window,
            access,
            helper: super::helper(cx),
            stage: Stage::Review,
            focus: cx.focus_handle(),
            _apply: None,
        }
    }

    pub(super) fn stage_name(&self) -> &'static str {
        match self.stage {
            Stage::Review => "review",
            Stage::Confirm => "confirm",
            Stage::Applying(_) => "applying",
            Stage::Result(_) => "result",
        }
    }

    fn access(&self, path: &std::path::Path) -> Access {
        self.access.get(path).copied().unwrap_or(Access::Gone)
    }

    fn removable(&self, access: Access) -> bool {
        access == Access::Removable
            || matches!(access, Access::NeedsHelper(_)) && self.helper.is_some()
    }

    fn figures(&self, cx: &App) -> Figures {
        let panel = self.panel.read(cx);
        let basket = panel.basket();
        let mode = panel.size_mode();
        let mut figures = Figures {
            count: basket.len(),
            total: basket.total(mode),
            now: 0,
            after_trash: 0,
            permanent_count: 0,
            trash_count: 0,
            trash: 0,
            helper_count: 0,
            password_count: 0,
        };
        for item in basket.items() {
            let size = item.sizes.get(mode);
            let access = self.access(&item.path);
            if !self.removable(access) {
                figures.helper_count += usize::from(matches!(access, Access::NeedsHelper(_)));
                continue;
            }
            figures.password_count += usize::from(matches!(access, Access::NeedsHelper(_)));
            figures.after_trash += size;
            match destination(basket.destination(item), access) {
                Destination::Permanent => {
                    figures.now += size;
                    figures.permanent_count += 1;
                }
                Destination::Trash => {
                    figures.trash += size;
                    figures.trash_count += 1;
                }
            }
        }
        figures
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        match self.stage {
            Stage::Review if self.figures(cx).permanent_count > 0 => self.stage = Stage::Confirm,
            Stage::Review | Stage::Confirm => self.start(cx),
            Stage::Applying(_) => {}
            Stage::Result(Report { emptying: true, .. }) => {}
            Stage::Result(Report {
                confirm_empty: true,
                ..
            }) => self.empty_trash(cx),
            Stage::Result(_) => window.close_dialog(cx),
        }
        cx.notify();
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.stage {
            Stage::Result(Report { emptying: true, .. }) => {}
            Stage::Result(report) if report.confirm_empty => report.confirm_empty = false,
            Stage::Review | Stage::Result(_) => window.close_dialog(cx),
            Stage::Confirm => self.stage = Stage::Review,
            Stage::Applying(applying) => applying.cancel.store(true, Ordering::Relaxed),
        }
        cx.notify();
    }

    fn toggle_permanent(&mut self, _: &TogglePermanent, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Review) {
            self.panel.update(cx, |panel, cx| {
                let permanent = !panel.basket().permanent();
                panel.basket_mut().set_permanent(permanent);
                cx.notify();
            });
        }
    }

    fn open_trash(&mut self, _: &OpenTrash, _: &mut Window, _: &mut Context<Self>) {
        if let Stage::Result(report) = &self.stage
            && !report.in_trash.is_empty()
            && let Err(error) = fs_ops::open_trash()
        {
            eprintln!("compactor: open the Trash: {error}");
        }
    }

    fn ask_empty_trash(&mut self, _: &EmptyTrash, _: &mut Window, cx: &mut Context<Self>) {
        if let Stage::Result(report) = &mut self.stage
            && !report.in_trash.is_empty()
            && !report.emptying
        {
            report.confirm_empty = true;
            cx.notify();
        }
    }

    /// Deletes what this apply moved to the Trash, by the paths the Trash gave back. The rest
    /// of the Trash stays.
    fn empty_trash(&mut self, cx: &mut Context<Self>) {
        let Stage::Result(report) = &mut self.stage else {
            return;
        };
        report.confirm_empty = false;
        report.emptying = true;
        let items = report.in_trash.clone();
        let deleting = cx.background_spawn(async move {
            items
                .into_iter()
                .map(|(location, size)| {
                    let result = fs_ops::delete_from_trash(&location);
                    (location, size, result)
                })
                .collect::<Vec<_>>()
        });
        self._apply = Some(cx.spawn(async move |this, cx| {
            let results = deleting.await;
            let _ = this.update(cx, |this, cx| {
                if let Stage::Result(report) = &mut this.stage {
                    report.emptying = false;
                    for (location, size, result) in results {
                        match result {
                            Ok(()) => {
                                report.in_trash.retain(|(path, _)| *path != location);
                                report.trashed.0 -= 1;
                                report.trashed.1 -= size;
                                add(&mut report.deleted, size);
                            }
                            Err(error) => report
                                .failed
                                .push((name(&location), format!("In the Trash: {error}"))),
                        }
                    }
                    cx.notify();
                }
            });
        }));
    }

    /// Starts removing the basket's items on a background thread.
    fn start(&mut self, cx: &mut Context<Self>) {
        let helper = self.helper.clone();
        let (jobs, skipped, root) = {
            let panel = self.panel.read(cx);
            let (jobs, skipped) =
                apply::plan(panel.basket(), |path| self.access(path), helper.is_some());
            (jobs, skipped, panel.root().to_path_buf())
        };
        #[cfg(feature = "control")]
        if control::enabled() && !control::may_delete_in(&root) {
            self.stage = Stage::Result(Report {
                refused: Some(
                    "The control channel only applies baskets inside the temporary folder.".into(),
                ),
                ..Report::default()
            });
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = async_channel::unbounded();
        let spawned = {
            let jobs = jobs.clone();
            let cancel = Arc::clone(&cancel);
            std::thread::Builder::new()
                .name("compactor-apply".into())
                .spawn(move || {
                    apply::run(&root, &jobs, helper.as_ref(), &cancel, |index, outcome| {
                        let _ = sender.send_blocking((index, outcome));
                    });
                })
        };
        if let Err(error) = spawned {
            self.stage = Stage::Result(Report {
                refused: Some(format!("Could not start: {error}")),
                ..Report::default()
            });
            return;
        }
        self.stage = Stage::Applying(Applying {
            outcomes: vec![None; jobs.len()],
            jobs,
            skipped,
            cancel,
            done: 0,
        });
        self._apply = Some(cx.spawn(async move |this, cx| {
            while let Ok((index, outcome)) = receiver.recv().await {
                let updated = this.update(cx, |this, cx| {
                    if let Stage::Applying(applying) = &mut this.stage {
                        applying.outcomes[index] = Some(outcome);
                        applying.done += 1;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| this.finish(cx));
        }));
    }

    /// Takes what went out of the tree and the basket and shows the result.
    fn finish(&mut self, cx: &mut Context<Self>) {
        let Stage::Applying(applying) = std::mem::replace(&mut self.stage, Stage::Review) else {
            return;
        };
        if let Some(scan_window) = self.scan_window.upgrade() {
            scan_window.update(cx, |scan_window, cx| {
                let rescan = {
                    let mut tree = scan_window.scan().write();
                    apply::update_tree(&mut tree, &applying.jobs, &applying.outcomes)
                };
                for id in rescan {
                    scan_window.rescan(id, cx);
                }
                scan_window.entries_removed(cx);
            });
        }
        let mode = self.panel.read(cx).size_mode();
        let mut report = Report::default();
        self.panel.update(cx, |panel, cx| {
            for (job, outcome) in applying.jobs.iter().zip(&applying.outcomes) {
                let size = job.sizes.get(mode);
                let name = name(&job.path);
                match outcome {
                    Some(Outcome::Trashed(location)) => {
                        add(&mut report.trashed, size);
                        report.in_trash.push((location.clone(), size));
                    }
                    Some(Outcome::Deleted) => add(&mut report.deleted, size),
                    Some(Outcome::Failed { reason, .. }) => {
                        report.failed.push((name, reason.clone()))
                    }
                    Some(Outcome::Unauthorized) => report.unauthorized += 1,
                    Some(Outcome::Cancelled) | None => report.stopped += 1,
                }
                if outcome.as_ref().is_some_and(Outcome::removed) {
                    panel.basket_mut().unmark(&job.path);
                }
            }
            panel.changed(cx);
        });
        report.skipped = applying
            .skipped
            .iter()
            .map(|skip| (name(&skip.path), skip.reason.clone()))
            .collect();
        self.stage = Stage::Result(report);
        cx.notify();
    }

    fn item_rows(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let palette = theme::palette(cx);
        let panel = self.panel.read(cx);
        let basket = panel.basket();
        let mode = panel.size_mode();
        range
            .filter_map(|index| {
                let item = basket.items().get(index)?;
                let (name, folder) = parts::name_and_folder(&item.path, panel.root());
                let access = self.access(&item.path);
                let (destination, muted) = match access {
                    Access::NeedsHelper(_) if !self.removable(access) => ("Needs the helper", true),
                    Access::Gone => ("Gone", true),
                    _ => match destination(basket.destination(item), access) {
                        Destination::Trash => ("Trash", false),
                        Destination::Permanent => ("Delete for good", false),
                    },
                };
                Some(
                    div()
                        .w_full()
                        .h(BASKET_ROW_HEIGHT)
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        // The hairline token matches the dialog surface in dark mode.
                        .border_b_1()
                        .border_color(palette.selection)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(if muted {
                                            palette.muted
                                        } else {
                                            palette.text
                                        })
                                        .child(name),
                                )
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis_start()
                                        .text_size(TEXT_SM)
                                        .text_color(palette.muted)
                                        .child(folder),
                                ),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(TEXT_SM)
                                .text_color(palette.muted)
                                .child(destination),
                        )
                        .child(
                            div().w(px(84.)).flex_none().flex().justify_end().child(
                                ui::figure(format::size(item.sizes.get(mode)))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if muted { palette.muted } else { palette.strong }),
                            ),
                        )
                        .into_any_element(),
                )
            })
            .collect()
    }

    fn review(&self, window: &Window, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let figures = self.figures(cx);
        let panel = self.panel.read(cx);
        let permanent = panel.basket().permanent();
        let mode_label = mode_label(panel.size_mode());
        // The list gives way to the figures and buttons in a short window.
        let room = (window.viewport_size().height - px(330.)).max(BASKET_ROW_HEIGHT * 2.);
        let height = (BASKET_ROW_HEIGHT * figures.count as f32).min(room);
        let mut stage = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(title(
                "Review the basket",
                format!(
                    "{}, {} {mode_label}",
                    format::items(figures.count as u64),
                    format::size(figures.total)
                ),
                palette,
            ))
            .child(
                div().border_t_1().border_color(palette.selection).child(
                    uniform_list(
                        "preview-items",
                        figures.count,
                        cx.processor(Self::item_rows),
                    )
                    .w_full()
                    .h(height),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(parts::figure_line(
                        "Free right away",
                        format::size(figures.now),
                        palette,
                    ))
                    .child(parts::figure_line(
                        "Free after emptying the Trash",
                        format::size(figures.after_trash),
                        palette,
                    )),
            );
        if figures.helper_count > 0 {
            stage = stage.child(
                div()
                    .text_size(TEXT_SM)
                    .text_color(palette.muted)
                    .child(format!(
                        "{} can't be removed without the helper and will be skipped.",
                        format::items(figures.helper_count as u64)
                    )),
            );
        }
        if figures.password_count > 0 {
            stage = stage.child(
                div()
                    .text_size(TEXT_SM)
                    .text_color(palette.muted)
                    .child(format!(
                        "macOS asks for an administrator's password to remove {}.",
                        format::items(figures.password_count as u64)
                    )),
            );
        }
        stage
            .child(
                div()
                    .id("permanent")
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .child(switch(permanent, palette))
                    .child(
                        div()
                            .flex_1()
                            .text_color(palette.text)
                            .child("Delete everything for good, skip the Trash"),
                    )
                    .child(ui::kbd("P", palette))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_permanent(&TogglePermanent, window, cx)
                    })),
            )
            .child(buttons(
                parts::button("cancel", "Cancel", "esc", Tone::Quiet, palette)
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(&Cancel, window, cx))),
                parts::button("apply", "Apply", "↩", Tone::Primary, palette).on_click(
                    cx.listener(|this, _, window, cx| this.confirm(&Confirm, window, cx)),
                ),
            ))
    }

    fn second_confirm(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let figures = self.figures(cx);
        let mut body = div().flex().flex_col().gap(px(6.)).text_color(palette.text).child(format!(
            "This frees {} right away. Deleted items don't go to the Trash and can't be restored.",
            format::size(figures.now),
        ));
        if figures.trash_count > 0 {
            body = body.child(div().text_color(palette.muted).child(format!(
                "{} more, {}, go to the Trash.",
                format::items(figures.trash_count as u64),
                format::size(figures.trash)
            )));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(TITLE_SIZE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.strong)
                    .child(format!(
                        "Delete {} for good?",
                        format::items(figures.permanent_count as u64)
                    )),
            )
            .child(body)
            .child(buttons(
                parts::button("back", "Back", "esc", Tone::Quiet, palette)
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(&Cancel, window, cx))),
                parts::button("delete", "Delete for good", "↩", Tone::Danger, palette).on_click(
                    cx.listener(|this, _, window, cx| this.confirm(&Confirm, window, cx)),
                ),
            ))
    }

    fn applying(&self, applying: &Applying, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let total = applying.jobs.len().max(1);
        let trash = applying.jobs.iter().all(|job| job.how == apply::How::Trash);
        let current = applying
            .jobs
            .get(applying.done)
            .map(|job| name(&job.path))
            .unwrap_or_default();
        let stopping = applying.cancel.load(Ordering::Relaxed);
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(title(
                if trash {
                    "Moving to the Trash"
                } else {
                    "Applying the basket"
                },
                format!("{} of {}  {current}", applying.done.min(total), total),
                palette,
            ))
            .child(
                div().h(px(4.)).rounded(px(2.)).bg(palette.selection).child(
                    div()
                        .h_full()
                        .rounded(px(2.))
                        .bg(palette.accent.bar)
                        .w(relative(applying.done as f32 / total as f32)),
                ),
            )
            .child(
                div().flex().justify_end().child(
                    parts::button(
                        "stop",
                        if stopping { "Stopping" } else { "Stop" },
                        "esc",
                        Tone::Quiet,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(&Cancel, window, cx))),
                ),
            )
    }

    fn result(&self, report: &Report, cx: &mut Context<Self>, palette: &Palette) -> Div {
        if report.confirm_empty {
            return self.confirm_empty(report, cx, palette);
        }
        let (trashed, deleted) = (report.trashed, report.deleted);
        let headline = if let Some(refused) = &report.refused {
            refused.clone()
        } else if deleted.0 > 0 {
            format!("Freed {}", format::size(deleted.1))
        } else if trashed.0 > 0 {
            format!("Moved {} to the Trash", format::size(trashed.1))
        } else if report.stopped > 0 || report.failed.iter().any(|(_, reason)| reason == "Stopped")
        {
            "Stopped".into()
        } else {
            "Nothing was removed".into()
        };
        let mut figures = div().flex().flex_col().gap(px(6.));
        if trashed.0 > 0 {
            figures = figures.child(parts::figure_line(
                format!("{} moved to the Trash", format::items(trashed.0 as u64)),
                format::size(trashed.1),
                palette,
            ));
        }
        if deleted.0 > 0 {
            figures = figures.child(parts::figure_line(
                format!("{} deleted for good", format::items(deleted.0 as u64)),
                format::size(deleted.1),
                palette,
            ));
        }
        if trashed.0 > 0 {
            figures = figures
                .child(parts::figure_line(
                    "Free right away",
                    format::size(deleted.1),
                    palette,
                ))
                .child(parts::figure_line(
                    "Free after emptying the Trash",
                    format::size(deleted.1 + trashed.1),
                    palette,
                ));
        }
        let mut stage = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(TITLE_SIZE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.strong)
                    .child(headline),
            )
            .child(figures);
        if !report.failed.is_empty() {
            stage = stage.child(problems(
                format!(
                    "{} failed, kept in the basket",
                    format::items(report.failed.len() as u64)
                ),
                &report.failed,
                palette.danger,
                palette,
            ));
        }
        if !report.skipped.is_empty() {
            stage = stage.child(problems(
                format!("{} skipped", format::items(report.skipped.len() as u64)),
                &report.skipped,
                palette.muted,
                palette,
            ));
        }
        if report.stopped > 0 {
            stage = stage.child(
                div()
                    .text_size(TEXT_SM)
                    .text_color(palette.muted)
                    .child(format!(
                        "Stopped before {}. They stay in the basket.",
                        format::items(report.stopped as u64)
                    )),
            );
        }
        if report.unauthorized > 0 {
            stage = stage.child(
                div()
                    .text_size(TEXT_SM)
                    .text_color(palette.muted)
                    .child(format!(
                        "No administrator's password was given, so the helper skipped {}. They stay in the basket.",
                        format::items(report.unauthorized as u64)
                    )),
            );
        }
        let done = parts::button("done", "Done", "↩", Tone::Primary, palette)
            .on_click(cx.listener(|this, _, window, cx| this.confirm(&Confirm, window, cx)));
        let row = div().flex().justify_end().gap(px(8.));
        stage.child(if report.in_trash.is_empty() {
            row.child(done)
        } else {
            row.child(
                parts::button("open-trash", "Open Trash", "T", Tone::Quiet, palette).on_click(
                    cx.listener(|this, _, window, cx| this.open_trash(&OpenTrash, window, cx)),
                ),
            )
            .child(
                parts::button(
                    "empty-trash",
                    if report.emptying {
                        "Deleting"
                    } else {
                        "Delete from the Trash"
                    },
                    "E",
                    Tone::Quiet,
                    palette,
                )
                .on_click(
                    cx.listener(|this, _, window, cx| {
                        this.ask_empty_trash(&EmptyTrash, window, cx)
                    }),
                ),
            )
            .child(done)
        })
    }

    /// Asks before deleting from the Trash what this apply moved there.
    fn confirm_empty(&self, report: &Report, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let size: u64 = report.in_trash.iter().map(|(_, size)| size).sum();
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .text_size(TITLE_SIZE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.strong)
                    .child(format!(
                        "Delete {} from the Trash?",
                        format::items(report.in_trash.len() as u64)
                    )),
            )
            .child(div().text_color(palette.text).child(format!(
                "This frees {} right away. Only what this basket moved to the Trash is deleted, \
                 the rest of the Trash stays.",
                format::size(size)
            )))
            .child(buttons(
                parts::button("back", "Back", "esc", Tone::Quiet, palette)
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(&Cancel, window, cx))),
                parts::button(
                    "delete",
                    "Delete from the Trash",
                    "↩",
                    Tone::Danger,
                    palette,
                )
                .on_click(cx.listener(|this, _, window, cx| this.confirm(&Confirm, window, cx))),
            ))
    }
}

impl Dialogue for Preview {
    fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    fn closable(&self) -> bool {
        matches!(self.stage, Stage::Review | Stage::Result(_))
    }
}

impl Render for Preview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = theme::palette(cx);
        let content = match &self.stage {
            Stage::Review => self.review(window, cx, &palette),
            Stage::Confirm => self.second_confirm(cx, &palette),
            Stage::Applying(applying) => self.applying(applying, cx, &palette),
            Stage::Result(report) => self.result(report, cx, &palette),
        };
        div()
            .key_context(DIALOG)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::toggle_permanent))
            .on_action(cx.listener(Self::open_trash))
            .on_action(cx.listener(Self::ask_empty_trash))
            .font_family(theme::SANS)
            .text_size(theme::TEXT_BASE)
            .text_color(palette.text)
            .child(content)
    }
}

fn add(sum: &mut (usize, u64), size: u64) {
    sum.0 += 1;
    sum.1 += size;
}

fn name(path: &std::path::Path) -> SharedString {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
        .into()
}

fn mode_label(mode: compactor_scan::SizeMode) -> &'static str {
    match mode {
        compactor_scan::SizeMode::Disk => "on disk",
        compactor_scan::SizeMode::Logical => "logical",
    }
}

pub(super) fn title(title: &'static str, line: String, palette: &Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(TITLE_SIZE)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.strong)
                .child(title),
        )
        .child(
            ui::figure(line)
                .text_size(TEXT_SM)
                .text_color(palette.muted),
        )
}

pub(super) fn buttons(cancel: impl IntoElement, go: impl IntoElement) -> Div {
    div()
        .flex()
        .justify_end()
        .gap(px(8.))
        .pt(px(4.))
        .child(cancel)
        .child(go)
}

/// A list of items that failed or were skipped, on a tint of `tone`.
fn problems(
    heading: String,
    items: &[(SharedString, String)],
    tone: Rgba,
    palette: &Palette,
) -> Div {
    let tint = Rgba { a: 0.08, ..tone };
    let line = Rgba { a: 0.3, ..tone };
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .rounded(theme::RADIUS)
        .bg(tint)
        .border_1()
        .border_color(line)
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.strong)
                .child(heading),
        )
        .children(items.iter().take(6).map(|(name, reason)| {
            div()
                .flex()
                .gap(px(8.))
                .text_size(TEXT_SM)
                .child(
                    div()
                        .flex_none()
                        .max_w(relative(0.45))
                        .truncate()
                        .text_color(palette.text)
                        .child(name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(palette.muted)
                        .child(reason.clone()),
                )
        }))
        .when(items.len() > 6, |list| {
            list.child(
                div()
                    .text_size(TEXT_SM)
                    .text_color(palette.muted)
                    .child(format!("and {} more", items.len() - 6)),
            )
        })
}

/// An on/off switch, filled in the danger color when on.
fn switch(on: bool, palette: &Palette) -> Div {
    div()
        .w(px(30.))
        .h(px(18.))
        .flex_none()
        .flex()
        .items_center()
        .px(px(2.))
        .rounded_full()
        .bg(if on {
            palette.danger_fill
        } else {
            palette.selection
        })
        .when(on, |track| track.justify_end())
        .child(div().size(px(14.)).rounded_full().bg(gpui::rgb(0xffffff)))
}
