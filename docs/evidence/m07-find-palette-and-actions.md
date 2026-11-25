# Milestone 07 evidence: find, palette and actions

Recorded 2026-11-25 on branch `t3/find-palette-actions`, source revision `61eea6d` (code) on top of milestone 03 (`ee94f33`).

## Machine and versions

- MacBook Pro, Apple M1 Pro, 10 cores, 32 GB, internal APFS SSD, macOS 27.0.1.
- Rust 1.100.0, `gpui-pre =0.3.14`, `gpui-component =0.11.0`, as pinned in milestone 01. No new dependency.
- Other agents built and scanned on the machine at the same time. Load averages were between 8 and 44 during the runs, so timings are upper bounds on a busy machine.
- Release binary: 30,217,048 bytes, against 23,884,072 for milestone 03's head (`ee94f33`) built the same way on this machine: 6.3 MB more. Most of it is likely gpui-component's text field and its editing engine, which milestone 03 didn't use and the linker dropped. Mach-O symbols carry no sizes, so this is not confirmed. A plain field on gpui's own text input handler would avoid it; that choice goes to Mike, see the open decision in the completion report.

## How it was driven

`cargo build --release -p compactor-app`, then `COMPACTOR_CONTROL=1 compactor <folder>`, driven over the control socket. Keys go through `Window::dispatch_keystroke`, so they pass the key map and key contexts as typed keys do. This milestone adds `type <id> <text>`, which types text one keystroke per character into the focused field, and the `state` line now reports the open overlay, its text, its results, the column filter, find's latency and the snapshot's timing.

Data: the generated trees in `$HOME/.cache/compactor-fixtures`, including the million-entry `capacity` tree, and `$HOME/Development` read-only as a real folder (2,254,919 entries). Nothing was deleted; this milestone has no delete path.

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| Every action appears in the palette with its shortcut, and running it from the palette does the same as the key | Pass. The palette lists every row of `KEY_MAP`, one entry per action and label (26 entries), with the first key as macOS glyphs (`dark-1100-palette.png`). Running a command closes the palette, focuses what had the keyboard and calls `Window::dispatch_action` from there, the same dispatch a key takes. Checked from the palette: "Toggle space on disk and logical size" switched `mode=disk` to `mode=logical`, "Move up" moved from `f007` to `f006`, "Back to parent" went from column 3 to 2, "Copy a summary of the column" filled the clipboard. |
| The footer shows only keys that apply to the selection and focus | Pass. Hints follow `When` for the selection as before, and hints of bindings in the columns' context show only while the columns have focus. With a field focused the footer reads "⌘I Size mode, ⌘K Commands, ⌘F Find" (`dark-1100-filter.png`); on the columns it shows Move, Open, Back, Rescan, Size mode, Commands, Quick Look, Filter, Find (`dark-1100-footer-columns.png`). The palette shows actions disabled when their context isn't where the keyboard was or they don't apply to the selection ("Back to parent" in the root column, `dark-720-palette.png`). |
| Fuzzy find on the million-entry fixture shows results while typing without dropping frames | Pass. See the numbers below. The search never runs on the main thread. The main thread copies names into a snapshot in steps of 20,000 entries, at most 1.5 ms per step on `capacity`. |
| Go to path lands on the right row for a nested path and says so when the path is outside the scan | Pass. `~/.cache/compactor-fixtures/capacity/t9/d4` + Tab listed `d40` to `d49`, `2` + Tab completed to `…/t9/d42/`, `f007` + Enter gave `columns=4 active=3 selected=…/capacity/t9/d42/f007`. `~/Library/Caches` said "Outside this scan of ~/.cache/compactor-fixtures/capacity" (`*-goto-error.png`). A missing name says "The scan has nothing named "f00" in ~/…/t9/d42". |
| Reveal, terminal, Quick Look and both copies work on a file and on a folder | Pass. Reveal on folder `d42` opened Finder on `t9` with `d42` selected; on file `f002` it opened `d42` with `f002` selected (read back from Finder's selection over AppleScript). Terminal on folder `t9` opened a shell in `…/capacity/t9`; on file `f002` in its folder `…/t9/d42` (read from the shells' working directories with `lsof`). Quick Look showed `f002` and, after moving to `d42`, the folder (the panel follows the selection), and Y closed it. Copy path gave `/Users/…/capacity/t9/d42`; copy summary gave one `size<TAB>name` line per row and `49.2 KB<TAB>Total`. Both copies on a file selection and a folder selection. The clipboard was restored afterwards. |
| Single-letter keys do nothing while a text field has focus | Pass for every field this milestone adds: the palette, find, go to path and the column filter. In each, `j k l h y r b space /` typed into the field as text (`query="jklhyrb /"`) while the selection, the column, the running jobs and the basket stayed as they were. The fields sit outside the columns' key context, and single letters bind only there and in the basket. |

## Find latency

From the keystroke that changed the query to its results arriving in the window (the `state` line's `latency_ms`), release build, warm cache, each query typed fresh after clearing the field:

| Tree | Entries | Snapshot (total / longest step on the main thread) | Query: matches, latency |
| --- | --- | --- | --- |
| `capacity` fixture | 1,001,012 | 29 ms / 1.5 ms | `f`: 1,000,000, 11.7 ms; `d4`: 190, 2.9 ms; `f00`: 28,000, 2.8 ms; `zz`: 0, 2.6 ms; `x9`: 0, 3.2 ms |
| `$HOME/Development` | 2,254,919 | 110 ms / 4.0 ms | `c`: 1,053,196, 20.5 ms; `cargo`: 7,164, 14.6 ms; `toml`: 29,364, 20.0 ms; `readme`: 48,444, 14.6 ms |

The first version searched on one thread and took 36 to 73 ms on `capacity` and about 320 ms on `$HOME/Development`. Splitting the names across the cores and rejecting ASCII names on bytes before scoring brought it to the numbers above. Each keystroke cancels the running search through a flag the threads check every 16,384 names.

While a scan runs, the snapshot is taken again every second, so new entries become findable. Opening find mid-scan on `$HOME/Development` searched 420,008 entries in 54 ms with the single-threaded search.

## Shortcut clashes

Every key of the map, checked against macOS conventions and the bindings gpui-component 0.11 registers (`Input`, `Root` and `TextView` contexts). No change to the map is proposed.

| Key | Finding |
| --- | --- |
| Cmd+C | gpui-component binds it to Copy in `Input` and `Root`. In a field with selected text the field copies it. With no text selected, the field passes it on, and it would reach Copy path; the overlay card and the filter bar stop Copy path, so it copies nothing there. On the columns, Copy path wins over `Root`'s Copy because the window's context is deeper. Checked: the clipboard kept its old text after Cmd+C in the filter field. |
| Cmd+Enter | gpui-component binds it to Enter (secondary) in `Input`, which submits the field and passes it on to Review and apply the basket. The card and the filter bar stop the basket action, so in a field it only submits the field. Milestone 04 should know this when it wires Apply. |
| Cmd+F | gpui-component binds it to Search in `Input`, for its code editor. A single-line field passes it on, so Cmd+F in any field opens find. Checked. |
| Esc | `Input` binds Escape and passes it on unless it has a menu or marked text to close, so Esc closes the overlay or clears the filter. Checked. |
| Up, Down, Enter, Tab | `Input` binds them. The overlay card takes Up and Down in the capture phase to move in its list, and Tab in go to path to complete. Enter reaches the overlays as the field's Enter event. |
| Cmd+K, Cmd+R, Cmd+T, Cmd+Shift+C, Cmd+I, Cmd+L, Cmd+Shift+R | Free. macOS uses Cmd+T and Cmd+Shift+C for the font and color panels, and Cmd+I for italic, only in apps with a Format menu, which Compactor doesn't have. |
| Cmd+Y, Cmd+Shift+G | Match Finder's Quick Look and Go to Folder. |
| Cmd+N, Cmd+O, Cmd+W, Cmd+Q | Standard meanings. |
| Single letters, Space, `/` | Bound only in the columns and the basket, so they never fire in a text field. |

## Screenshots

In `docs/evidence/m07/`, not tracked by Git, each at 1100x700 and 720x420 in dark and light, on the `capacity` fixture:

| File | Shows |
| --- | --- |
| `{dark,light}-{1100,720}-palette.png` | The palette filtered to "re", a disabled command, shortcuts on the right |
| `{dark,light}-{1100,720}-filter.png` | The column filter "d7" at the bottom of the second column, the footer without the column keys |
| `{dark,light}-{1100,720}-goto-error.png` | Go to path with a path outside the scan |
| `{dark,light}-{1100,720}-find.png` | Find results for "d4" with parent folders, sizes and the match count |
| `dark-1100-footer-columns.png` | The footer with the columns focused |

## Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass: 33 app tests, 17 new (fuzzy ranking, find ranking and limit, go to path resolve and completion, the column filter in the navigator, the summary text, the key glyphs, footer hints by focus), the scanner's tests unchanged |

Run with `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-find`.

## Not verified

- Typing on a physical keyboard. Keys came through the control channel, which goes through the key map but not through AppKit's text input. One difference showed up: a simulated Enter also reports an unchanged-text change, which the overlays now ignore.
- The Quick Look panel uses a data source set directly instead of the responder chain, because gpui's window doesn't take part in it. No warning appeared in the app's stderr during the runs. Space and arrows in the panel itself, when the user clicks it to make it key, were not tried.
- Clicking rows in the palette and find, and clicking outside to close. Not exercised.
- The terminal app comes from `platform::terminal::app()`, which returns "Terminal" until milestone 06's preferences replace it. Other terminal apps were not tried.
