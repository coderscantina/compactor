# Milestone 03: scan window

## Outcome

`compactor <path>` opens a window that fills with size-sorted columns while the scan runs. The user walks the tree with arrows or hjkl, sees each row's share as a bar, and can rescan what is selected.

## Dependencies and ownership

Requires 01 and 02. App owns `crates/compactor-app`, the design tokens and the key map in [design.md](../design.md). Decisions: [0005](../decisions/0005-columns-picker-and-windows.md), [0002](../decisions/0002-sizes-are-space-on-disk.md).

## Work

1. Design round first, with the `design-variants` skill: the scan window with the basket panel (empty and filled) and the picker, in dark, at 1100x700 and 720x420. Mike rates the variants, and the result goes into the settled rules of [design.md](../design.md). This step needs only milestone 01.
2. Tokens for both themes and the accent presets, named by role.
3. The column element: a virtualised list of rows with name, size, bar, and the quiet states (blocked, linked, another volume).
4. Column navigation with arrows and hjkl, horizontal scrolling that keeps the newest column in view, selection kept per column.
5. Streaming: apply scan batches at most once per frame, re-sort a column at most twice a second, never move the selected row away from the cursor.
6. Header with the target name, volume figures and scan progress. The "Not accounted for" row with its detail line.
7. The path bar (path, size, item count, modified date read on demand) and the key footer.
8. Toggle between space on disk and logical size.
9. Rescan the selected item or folder with R and the whole window with Cmd+Shift+R, with a visible busy state on the rescanned row.
10. The layout slot for the basket panel, empty for now.
11. A path argument on the command line. Without one, the app opens a folder chooser until milestone 06 adds the picker.

## Acceptance criteria

- Scanning the million-entry fixture, the first rows appear while the scan runs and the window stays responsive to keys throughout.
- Every row of a finished column matches the scanner's numbers, in both size modes.
- The whole window can be used without a pointer: move, open, go back, rescan, toggle sizes.
- A rescan of a folder changed on disk updates that column and every ancestor's size.
- Nothing clips or overflows at 1100x700 and 720x420, in dark and light.
- Blocked folders show a lock and the header says how many there are.

## Evidence and handoff

Report in `evidence/m03-scan-window.md`, screenshots in `evidence/m03/`. Milestones 04 to 07 build on this window.
