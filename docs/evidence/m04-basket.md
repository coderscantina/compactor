# Milestone 04 evidence: basket

Recorded 2026-11-25 on branch `t3/implement-basket-milestone`, based on `ee94f33` (milestone 03 merged). The source revision is the commit that adds this report.

## Machine and versions

- MacBook Pro, Apple M1 Pro, 32 GB, internal APFS SSD, macOS 27.0.1 (26A434).
- Rust 1.100.0, `gpui-pre =0.3.14`, `gpui-component =0.11.0`, `objc2 0.6.5` with `objc2-foundation 0.3.2`, the versions gpui already builds.
- Debug build, `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-basket`. Other agents built and scanned on the machine at the same time.

## Safety

Every delete, Trash move and Apply ran on trees generated under a fresh `mktemp -d` in `$TMPDIR`: copies of the `rules`, `links` and `deep` correctness fixtures with larger files added, a read-only `locked` folder holding a file, and a generated 100,000-file tree for the cancel check. Nothing ran on `$HOME/.cache/compactor-fixtures` itself or on real folders, and the real Trash was never emptied.

Guards in the code:

- `basket::apply::run` checks each path right before removing it: absolute, strictly inside the scan root, never the root itself (`inside`, unit tested).
- `fs_ops::delete_from_trash` refuses any path without a `.Trash` or `.Trashes` component.
- While `COMPACTOR_CONTROL=1` is set, Apply refuses unless the scan root is inside `$TMPDIR` (`control::may_delete_in`). This also covers an Apply driven by keys through the channel.

## How it was driven

`COMPACTOR_CONTROL=1 compactor <temp tree>`, keys through the control socket (`keys <id> j space l b cmd-enter p enter escape e t cmd-w cmd-q`), which go through the same key map and key contexts as typed keys. The new `basket <id>` request prints the count, total, permanent switch, preview stage and items. One script ran the whole flow for each appearance and size on a fresh tree: mark four items (one of them the read-only folder), screenshot, focus the panel, open the preview, switch to permanent and open the second confirm, step back, apply to the Trash, delete the trashed items from the Trash, close with a filled basket, quit with a filled basket.

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| Marking three folders and applying moves them to the Trash, the columns and every ancestor update without a rescan, the result states the total | Pass. `tests/basket_apply.rs` trashes three generated folders and checks they are gone and the tree's totals equal a fresh scan of the same folder. In the app, `node`, `rust` and `php` went to the Trash, the header dropped from 72.9 MB to 6.5 MB and `rules` from 72.5 MB to 6.1 MB with `jobs=0` (no rescan), and the result read "Moved 66.4 MB to the Trash" (`*-result.png`). |
| Permanent delete removes the files and asks twice | Pass. P switches the basket, Enter on the preview opens "Delete 4 items for good?" with the size, and only Enter there deletes (`*-confirm.png`, `dark-1100-result-permanent.png`). `a_permanent_delete_removes_the_files` checks the files are gone and the totals match a fresh scan. |
| The preview's totals equal the sum of the marked items in the current size mode | Pass. The total is the sum of the items' sizes in the window's mode, exact because a marked folder absorbs the items inside it (`totals_sum_the_items_in_each_mode`). In the app, `basket` printed `total=66682880` and the four items sum to 66,682,880 bytes; the preview shows 66.7 MB. |
| Closing or quitting with a filled basket shows the notice, cancelling keeps the window and the basket | Pass for Cmd+W and Cmd+Q in all four runs: the notice opened, Esc kept the window (`windows` still listed it) and `basket` still held the item (`*-close-notice.png`, `*-quit-notice.png`). The red close button goes through the same check via `on_window_should_close`. |
| No path exists by which a single key removes a file | Pass. Space only marks. Removing takes Cmd+Enter to open the preview and Enter to apply; a permanent delete takes a third key in the second confirm, and deleting from the Trash takes E and Enter. `fs_ops::trash`, `fs_ops::delete` and `fs_ops::delete_from_trash` are called only from the preview's apply and Trash steps. |
| A failed delete is reported per item and the rest still applies | Pass. The read-only `locked` folder failed with "Permission denied" for both destinations while the other three items went, and it stays in the basket (`*-result.png`). `a_failing_item_reports_itself_and_the_rest_still_applies` checks the same on a generated tree, including the totals. |
| Mark, review, switch destination, apply and cancel all work without a pointer | Pass, through the key map only: Space, B, arrows and j/k in the panel, Space or Backspace to unmark there, Cmd+Enter, P, Enter, Esc. |

## Also checked

- **Covered rows**: inside a marked folder, rows show an accent ring and Space returns `Covered` (`*-marked.png`, the `vendor` column).
- **Needs the helper**: a file inside the read-only folder shows "Needs the helper" in the preview, a note says it will be skipped, and the result lists it as skipped with the reason (`dark-1100-helper.png`, `dark-1100-helper-emptied.png`).
- **Stop**: a permanent delete of a 100,000-file folder was stopped with Esc. The delete stopped between entries, the result said "Stopped", the folder was rescanned, and the tree then counted 96,244 entries, the same as `find` (`dark-1100-applying.png`, `dark-1100-stopped.png`). That folder had been marked while the scan still ran.
- **Selection after Apply**: the selection moves to the next row in the same column (`lonely` after `node`, `rust` and `php` went), or to the parent column when the column empties.
- **Item ids after a rescan**: items are kept by path and find their new entry after a full rescan (`items_find_their_entry_again_after_a_rescan`). An item whose path is gone drops out once no scan runs.

## Emptying the Trash

What was tried and found:

- **The whole Trash through Finder** (`tell application "Finder" to empty trash`): Apple Events to Finder need the Automation permission, a system prompt the first time, plus the `com.apple.security.automation.apple-events` entitlement and `NSAppleEventsUsageDescription` in the bundle. Not run here: in a terminal that may already hold the permission it would empty Mike's real Trash.
- **Removing the contents of `~/.Trash` directly**: listing `~/.Trash` fails without Full Disk Access (`/bin/ls ~/.Trash` exits 1 in this shell, which has none). Emptying everything this way needs Full Disk Access.
- **Deleting only what this Apply moved to the Trash**: `trashItemAtURL` returns where each item went, and deleting that exact path worked without Full Disk Access and without any prompt, in the integration test and in the app (66.4 MB freed per run, `*-empty-confirm.png`, `*-emptied.png`).

What shipped: the result offers "Delete from the Trash" (E), which asks once more, then deletes exactly the items this Apply trashed and nothing else in the Trash, and "Open Trash" (T), which opens `~/.Trash` in Finder through `/usr/bin/open`. This finding goes to Mike: emptying the whole Trash would cost the Automation prompt, the scoped delete costs nothing. The check ran from a terminal without Full Disk Access; a signed bundle may be treated differently and should be checked once in milestone 09.

## Screenshots

In `docs/evidence/m04/`, not tracked by Git. For each of `dark-1100`, `dark-720`, `light-1100`, `light-720`:

| File | Shows |
| --- | --- |
| `<mode>-marked.png` | Marked rows, covered rows in the next column, the filled panel |
| `<mode>-panel.png` | The panel with focus and its selected item |
| `<mode>-preview.png` | The preview with destinations and both figures |
| `<mode>-confirm.png` | The second confirm of a permanent delete |
| `<mode>-result.png` | The result after moving to the Trash, with the failed item |
| `<mode>-empty-confirm.png`, `<mode>-emptied.png` | Deleting the trashed items from the Trash |
| `<mode>-close-notice.png`, `<mode>-quit-notice.png` | The notices for close and quit |

Plus `dark-1100-preview-permanent.png` (the switch on), `dark-1100-result-permanent.png`, `dark-1100-helper*.png`, `dark-1100-applying.png` and `dark-1100-stopped.png`.

## Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass: 30 app unit tests (basket model, apply guard, delete and access, key map hints), 3 integration tests on generated trees, the scanner's tests unchanged |

## Not verified

- A signed bundle: Trash behaviour and TCC were checked from a terminal-launched debug binary only.
- Quitting from the Dock or the app menu with the pointer: Cmd+Q and the Quit action go through the notice; a Dock quit may go through AppKit's terminate path, which wasn't exercised.
- Pointer use beyond the buttons' click handlers: clicks on Review, Apply, the switch and the panel rows were not driven.
- Progress inside one large item: the bar counts items, so a single large folder shows 0 of 1 until it finishes.
- Trash items from three early runs whose screenshots failed on a script bug: they ran the same keys, including E and Enter to delete the trashed items from the Trash, but there is no screenshot of that step. `~/.Trash` can't be listed to confirm.
- Release binary size with `objc2-foundation` features added: not measured.
- CI: the branch is not pushed.
