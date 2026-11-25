# Milestone 03 evidence: scan window

Recorded 2026-11-25 on branch `t3/implement-scan-window`, source revision `8a0791e`. Step 1 of the brief, the design-variants round, was skipped on instruction: Mike rates the real window instead. The screenshots below are what he rates.

## Machine and versions

- MacBook Pro, Apple M1 Pro, 10 cores, 32 GB, internal APFS SSD, macOS 27.0.1 (26A434).
- Rust 1.100.0, `gpui-pre =0.3.14`, `gpui-component =0.11.0`, as pinned in milestone 01.
- Other agents were building and scanning on the machine at the same time. Load averages were between 9 and 21, so timings below are comparisons on a busy machine, not targets.
- Release binary: 23,877,272 bytes (`debug = "line-tables-only"`, not stripped), against 22,729,864 for milestone 01's empty window with gpui-component.

## How it was driven

`cargo build --release -p compactor-app`, then `COMPACTOR_CONTROL=1 compactor <folder>`. Keys went through the control socket (`keys <id> j l cmd-i r`), which calls `Window::dispatch_keystroke`, so they pass the same key map and key contexts as typed keys. Screenshots came from the socket's `screenshot` request (`screencapture -l` on the window). `appearance dark|light` overrides the system appearance for the theme; `size` resizes the window.

Data, all read-only:

- The generated trees in `$HOME/.cache/compactor-fixtures` (`scripts/fixtures.sh all`), including the million-entry `capacity` tree.
- A three-folder tree generated in the session scratchpad for the rescan check.
- `$HOME/Development` and `/` as real folders.

Nothing was deleted. The window has no delete path.

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| First rows appear while the million-entry scan runs, keys stay responsive | Pass. Rows show within the first second (`dark-1100-scanning.png`, 124,275 items in). During the scan of `capacity`, 40 key presses alternating `j` and `k`, each followed by a `state` read: median 25.9 ms, p95 32.9 ms, max 33.5 ms per round trip, which includes the control channel's 15 ms poll. |
| A finished column matches the scanner's numbers in both size modes | Pass. Rows read `Entry::size` in the window's mode and nothing else. `capacity` shows 37.7 MB on disk and 26.8 MB logical with 1,001,010 items; the manifest says 37,658,624 bytes, 26,772,500 bytes and 1,001,010 entries. `dark-1100-logical.png` shows the logical mode. |
| Usable without a pointer: move, open, back, rescan, size toggle | Pass, through the key map: `j`/`k`/arrows, `l`/Right/Enter, `h`/Left, `r`, Cmd+Shift+R, Cmd+I. `state` confirmed each step (for example `columns=4 active=3 … selected=…/capacity/t4/d70/f005`). |
| A rescan of a changed folder updates the column and every ancestor | Pass. In the generated tree, a 600 KB file was added under `alpha/inner`, then `r` on `alpha`: `alpha` went from 155.6 KB to 757.8 KB and moved above `beta` (401.4 KB), and the header total went from 557.1 KB to 1.2 MB, matching `du -sk` (1,132 KB). The busy state on the row while it runs: `dark-1100-rescanning.png`. |
| Nothing clips or overflows at 1100x700 and 720x420, dark and light | Pass on the screenshots below. Long names end in an ellipsis inside their column, the path bar cuts long paths at the start, the header drops volume figures from the end and the footer drops whole hints. |
| Blocked folders show a lock and the header says how many | Pass. `blocked/locked` shows "No access" with a lock and a dash for its size, the header says "1 folder blocked" (`dark-1100-blocked.png`, `light-720-blocked.png`). Scanning `/` showed "5 folders blocked". |

Also checked:

- **Not accounted for**: scanning `/` (a volume root) ends the root column with "Not accounted for", and the path bar names the causes when it is selected (`dark-1100-volume.png`, `dark-720-volume.png`, `light-720-volume.png`). The header shows used, free and capacity; at 720 px capacity drops out. These shots are mid-scan, so the row is still large.
- **Linked**: the `links` fixture shows the second paths of a hard-linked file as "Linked" with 0 bytes (`*-links.png`).
- **Other volume**: `/dev` on `/` shows "Other volume" with a drive icon.
- **Size toggle keeps the row in place**: after Cmd+I the selected row stays at the same height while the column re-sorts around it.
- **Real folder**: `$HOME/Development` streamed past 1.8 million entries in a debug build with the window responsive. Its screenshots are not kept.
- **Memory while scanning `/`** (release, read from `ps`): 80 MB resident at 2.4 million entries, 106 MB at 5.5 million. Informational only; milestone 02 owns the memory target.
- **Scan time with the window open**: 12.1 to 14.9 s for `capacity` in the window, 15.2 s for the scanner's own release test run at the same time. The window doesn't slow the scan measurably.

## Screenshots

In `docs/evidence/m03/`, not tracked by Git:

| File | Shows |
| --- | --- |
| `dark-1100-scanning.png` | The fixtures root early in the scan |
| `dark-1100-links.png`, `light-1100-links.png`, `dark-720-links.png`, `light-720-links.png` | Three columns, the preview column, "Linked" rows |
| `dark-1100-capacity.png`, `light-1100-capacity.png`, `dark-720-capacity.png`, `light-720-capacity.png` | Four columns deep in the million-entry tree, sideways scroll, bars |
| `dark-1100-blocked.png`, `light-720-blocked.png` | A blocked folder and the header count |
| `dark-1100-logical.png` | Logical size mode |
| `dark-1100-rescanning.png` | The busy row and the header during a rescan |
| `dark-1100-volume.png`, `dark-720-volume.png`, `light-720-volume.png` | `/` with volume figures and "Not accounted for" |

## Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass: 16 app tests (navigation on `TreeBuilder` trees and a real rescan, key map, size and count formatting, AA contrast of every token pair and accent), the scanner's tests unchanged |

## Not verified

- The folder chooser: running without a folder and Cmd+O open the system panel through `App::prompt_for_paths`. It wasn't opened during this run, because it is a modal panel outside the control channel.
- Keys typed on a physical keyboard. The control channel dispatches keystrokes into the window, past the OS event path but through the same key map.
- Mouse: clicking a row selects it and focuses the columns. Not exercised.
- A finished scan of `/`. It was stopped after about 3 minutes at 7 million entries; the "Not accounted for" figures in the screenshots are from mid-scan.
- Purgeable space: `Volume::purgeable` is still `None`, so the header never shows it.
- CI: the branch is not pushed.
