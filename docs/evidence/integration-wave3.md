# Integration wave 3: milestones 04 to 07

Recorded 2026-11-25 on `milestone/v1`. Milestones 04 (basket), 05 (rules tag and lens) and 06 (picker, settings, preferences) were already merged. This run merged 07 (find, palette, actions), glued the four together and walked the whole app by keyboard. Code at `ed939be`, docs in the commit that adds this file.

## Machine and versions

- MacBook Pro, Apple M1 Pro, 32 GB, internal APFS SSD, macOS 27.0.1.
- Rust 1.100.0, `gpui-pre =0.3.14`, `gpui-component =0.11.0`.
- `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-main`. Other agents built at the same time, load average 16 to 23.
- Release binary: 31,785,128 bytes (`debug = "line-tables-only"`, not stripped), against 30,217,048 for 07 alone and 30,405,608 for 06 alone.

## Merge of milestone 07

`🔀 merge milestone 07: find, palette and actions` (`e96622c`). Conflicts and how each was resolved:

| File | Resolution |
| --- | --- |
| `actions.rs` | 07's `Hint { when, footer }` with `applies()` kept. `Selection` got both 04's `basket` and 07's `columns`. The footer test combines both sides' cases. |
| `scan_window/mod.rs` | Both field sets (05's `reclaimable`, 07's `overlay` and `filter`). Every handler of both sides; 07's plain `CloseWindow` gave way to 04's, which asks first with a filled basket. The columns sit in 07's relative wrapper for the filter bars, inside 05's "lens hides the columns" branch, under 06's access strip and 05's error strip. |
| `reclaimable/*` | 05's `close_overlay` and `overlay_open` clashed with 07's names: now `close_lens` and `lens_open`. The lens and the rules view no longer handle Esc themselves; the window's `dismiss` does, in order. |
| `scan_window/palette.rs` | 05's keyless rows (built-in rules, rules file) made `keys[0]` panic when the palette opened. A keyless command now shows no key. |
| `control.rs` | Both request lists in the doc. `describe` takes `cx` as 07 changed it. |
| `lib.rs`, `platform/mod.rs` | Module lists merged: `full_disk_access`, `volumes` from 06 next to `finder`, `quick_look`, `terminal` from 07. |
| `docs/milestones/README.md` | Rows of 04 to 06 from `milestone/v1`, 07's row from its branch. |

## Glue

| # | Item | State |
| --- | --- | --- |
| 1 | Lens to basket | Done. `basket::attach` registers a `LensMarker` that marks with `MarkOrigin::Lens` (permanent by default). The trait now passes the tree and id, since the lens runs inside the window's update where the panel can't read the window. Space in the lens marks or unmarks, Cmd+A marks every unmarked row, marked rows show the accent dot. On a fresh copy of `rules`, Cmd+L, Cmd+A, Cmd+Enter, Enter, Enter deleted exactly the five folders in `rules.expected` and their contents (diff of `find` before and after), the decoys stayed. |
| 2 | Empty basket total | Done. The empty panel shows "Reclaimable" with the scan's total in the window's size mode and "⌘L Reclaimable lens" under it. It follows the scan and drops to 0 bytes once the matches are applied (`dark-1100-01-scan.png`, `dark-1100-18-result.png`). |
| 3 | Terminal app | Done. The stub is gone, Open in terminal reads `prefs::terminal_app`. With "NoSuchTerminalApp" typed in settings, Cmd+T logged `Unable to find application named 'NoSuchTerminalApp'`. |
| 4 | Esc order | Done, with one deliberate change: palette, find or go to path first, then the lens or the rules view, then the filter. The lens covers the columns, so a filter under it is not the topmost thing; the brief's literal order would clear a filter nobody sees. Checked with a filter, the lens and the palette open together: three Esc closed them in that order. The basket preview and the notices hold the keyboard in their own context and won: Esc with the preview over the lens closed only the preview. |
| 5 | Key clashes in fields | Done, checked for every field. Picker path field, filter, find, go to path, palette: typing `jklhyrbpet`, Space, Cmd+C and Cmd+Enter left the selection, the basket (5 items, preview closed) and the clipboard (a sentinel) unchanged, and the text went into the field. Settings terminal field: `jklh pyb` and Space typed into it, focus and accent unchanged. In the picker field Cmd+Enter submits the field, which is the field's own Enter. |
| 6 | Palette coverage | Done. 37 commands: every key map row, plus "Switch the basket between the Trash and delete for good" (P in the preview), "Open the Trash", "Grant Full Disk Access", "Hide the Full Disk Access hint". Commands that don't apply show disabled: basket commands with an empty basket, the access commands without the strip. "Hide the Full Disk Access hint" from the palette hid the strip and wrote `access_hint = false`. While the lens is open the actions on the selection (Quick Look, reveal, terminal, copy path) act on the lens's row, so the palette's enabled state matches what they do. |
| 7 | Footer | Done. `Selection` has `markable` and a `Focus` of columns, basket or other. On a row inside a marked folder there is no "Space Mark" (`dark-1100-14-covered.png`). With the basket focused the footer reads Move, Space Unmark, B Columns, Size mode, Commands, Review, Find, Reclaimable (`dark-1100-15-basket-focus.png`). |
| 8 | Design facts | Done in `docs/design.md`: the overlay card, the column filter, the lens layout, the empty basket, the footer by focus, and the second key table "Inside the basket preview". Lens tags still have no icon. |
| 9 | Flaky cancel test | Done. Bound 3 s, the measured time printed, the outcome and thread-count checks kept. Measured 73 ms at load 23. |
| 10 | Volume header | Done for the header: while the first scan runs and `tree.volume()` is still `None`, it shows no figures instead of a folder's "on disk". A root rescan keeps the volume, so it never flashes. The picker reads volumes itself with `statfs` before its first frame and never used `tree.volume()`. The first 130 ms were not caught on a screenshot, see below. |

## Defects found in the walk and fixed

- **Keys dead over the lens** (`ed939be`). With the lens open, focus could land on the hidden columns: after unmarking the last basket item (the panel hands focus back to the columns), or after a filter Enter that arrived late. Then no key reached any handler, Esc included, and the palette stayed open. The window now moves such focus to the lens. Find and go to path close the lens when they jump, so their result is visible.
- **Path bar under the lens** showed the hidden column selection while the actions acted on the lens's row. It now shows the lens's row (`dark-1100-13-lens-pathbar.png`).
- **Palette crash on keyless commands**, fixed in the merge (see above).

## Walk

Release build, `COMPACTOR_CONTROL=1`, `COMPACTOR_PREFS_DIR` and `COMPACTOR_RULES_FILE` in a `mktemp -d` folder under `$TMPDIR`. The tree was a copy of the `rules`, `links`, `deep` and `names` fixtures plus a 40 MB, a 12 MB, a 20 MB and an 8 MB generated file and a `chmod 000` folder for the blocked count and the access strip. Keys went one per request where order mattered: several keys in one `keys` request run in one update, so a field's Enter event lands after the later keys.

Order: picker (Tab to the field, type the temp path, Enter), Cmd+Shift+R after adding the files, j/l, Cmd+I twice, R, `/` filter, Cmd+F find, Cmd+Shift+G go to path with Tab completion, Cmd+K palette, Y Quick Look on a file (System Events listed the "Quick Look" window, Y closed it), Cmd+L lens, Space and Cmd+A in the lens, Space in the columns, B, Cmd+Enter, P on and off, Enter to apply to the Trash, E and Enter to delete exactly those items from the Trash, Cmd+W with a filled basket (Esc kept it), settings with the accent set to amber, light appearance, Cmd+Q with a filled basket. Read-only: find on `capacity` (1,001,012 entries: "d4" 190 results in 6.0 ms, "f00" 28,000 in 10.3 ms, snapshot 46 ms with 3.4 ms longest step) and a scan of `/` for the volume header.

Screenshots in `docs/evidence/integration/`, not tracked by Git: `dark-1100-01` to `-28` for each step, `dark-720-01` to `-07` (filled basket, palette, find, go to path, filter, lens, preview), `light-1100-01` to `-05`, `light-720-01` and `-02`, the picker and settings in both appearances. Every one was looked at. No clipping or overlap was found between the lens, the overlays, the strips and the basket panel at either size; the preview dialog fits 720x420.

## Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass: 56 app unit tests, 3 basket integration tests, the scanner's tests |
| `COMPACTOR_FIXTURES=$HOME/.cache/compactor-fixtures cargo test -p compactor-scan -- --ignored` | pass, after removing two `.DS_Store` files Finder had written into the shared `capacity` fixture at 15:58 (before this walk, likely 07's reveal check). The first run failed on 2 extra entries. |

## Not verified

- The first ~130 ms of a scan's header: the control channel's first screenshot came after the volume was read. The change is two lines and was read, not seen.
- "Grant Full Disk Access" from the palette: it opens System Settings, so it was left alone. It calls the same function as the strip's button, which 06 checked.
- Physical keyboard and pointer: everything came through the control channel's keystrokes.
- Go to path with `/var/...` for a scan of `/private/var/...`: says "Outside this scan". Listed under Known gaps, not fixed here, as the fix belongs in path resolution for both Enter and Tab.
- Emptying the whole Trash: not built, as recorded by 04.
