# Milestone 06 evidence: picker, preferences and appearance

Recorded 2026-11-25 on branch `t3/picker-preferences-appearance`, started from `ee94f33` (milestone 03 merged). The first commit is `bb9e3e6`. The report and the last fixes are in the commit that adds this file.

## Machine and versions

- MacBook Pro, Apple M1 Pro, macOS 27.0.1 (26A434), internal APFS SSD.
- Rust 1.100.0, `gpui-pre =0.3.14`, `gpui-component =0.11.0`, `objc2-foundation 0.3.2` (already in `Cargo.lock` through gpui).
- Other agents were building and scanning at the same time. Load averages were between 33 and 61, so the timings below compare runs on a busy machine and aren't targets.
- Builds in `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-picker`, as the integration owner asked.

## How it was driven

`COMPACTOR_PREFS_DIR=<scratch folder> COMPACTOR_CONTROL=1 compactor`, with requests over the control socket. Keys went through `Window::dispatch_keystroke`, so they pass the same key map and contexts as typed keys, and typed characters reach the path field through the window's input handler. New requests: `picker`, `settings`, `scan <path>`, `accent <name>`, and `state` answers for the picker and the settings window too. The real preferences file in `~/Library/Application Support/com.coderscantina.compactor/` was never read or written.

Data, read-only: the generated trees in `$HOME/.cache/compactor-fixtures`, `/System/Library`, and the home folder (the home scan was closed after a second). A 40 MB APFS disk image made with `hdiutil create` in the session scratchpad, attached, scanned, detached and deleted. Nothing was deleted by the app.

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| With no argument the app opens the picker, and every target type starts a scan | Pass for a volume (Enter on the mounted disk image opened "Compactor Test"), home (Enter on Home opened `mwallner`), a recent folder (Enter on `deep`), a typed path (`~/.cache/compactor-fixtures/links` and Enter). A typed path that doesn't exist says so under the list (`picker-error.png`). A dropped folder: the drop handler is in place but no real drag was made, see below. Cmd+O opened the system "Open" panel. Scanning a path that has a window brings it forward instead of opening a second one (`windows` stayed at one `links` window). |
| Two scans run at once without slowing each other's windows | Pass. Release build, `capacity` (1,001,010 items) alone: scan 27.2 s, a `j`/`k` key plus `state` round trip every turn, median 33.4 ms, p95 37.0 ms. `capacity` and `/System/Library` at once: 29.1 s and 28.7 s, median 33.4 and 33.0 ms, p95 42.9 and 41.2 ms. Each round trip includes the control channel's 15 ms poll. |
| Preferences survive a restart, deleting the file gives the defaults | Pass. Light appearance, logical default size and three recents set in one run were there after a restart (`picker-light`, the scan window opened in logical mode). Unit tests cover the round trip, a missing file, a file that isn't UTF-8 and lines that don't parse. A file with `access_hint = false` hid the Full Disk Access strip after a restart. |
| Every screen passes a look in dark and light with each accent, text contrast holds | Pass, see the screenshots and the contrast table below. |
| The picker and the settings window can be used without a pointer | Pass. Picker: Tab moves between the path field and the list, arrows and j/k move, Enter scans. Settings: Tab, Shift+Tab, Up/Down and j/k move between controls (also out of the terminal field), Left/Right and h/l change a choice, Space flips the switch and presses Clear. The `state` request confirmed each step, and the file held the saved values. |
| Mounting and unmounting a disk image updates the picker | Pass. "Compactor Test" showed up within the two-second poll after `hdiutil attach` and went after `hdiutil detach` (`picker-mounted-dark.png`, `picker-unmounted-dark.png`). The selection followed its path into the recent folders. Attached with `-nobrowse`, it stayed out of the list. |

Also checked:

- **Closing the last window quits**: closing the picker and then the last scan window ended the process.
- **Cmd+N** in a scan window brought the picker back. Cmd+, opens the settings window; both are single windows that come forward when open.
- **Full Disk Access**: the `blocked` fixture shows the strip under the header once its scan ends (`access-hint-*.png`), at 1100 and 720 wide. `open` on `x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles` opened System Settings on the "Full Disk Access" pane once, which was then quit. The strip doesn't show when the app can already read the user's TCC database.
- **Settings apply at once**: changing the accent or appearance in the settings window recolored the picker and the scan window in the same frame. The default size mode applies to scan windows opened afterwards; open windows keep their own Cmd+I state.

## Contrast

WCAG ratios of the tokens in `theme.rs`, after this milestone's changes. Text needs 4.5:1, the bars 3:1 as graphics. The test `text_meets_aa_in_both_modes_and_every_accent` checks every row.

| Ink | Dark: frame, canvas, raised, selection, quiet selection, hover | Light: frame, canvas, raised, selection, quiet selection, hover |
| --- | --- | --- |
| strong | 18.14, 17.06, 15.78, 12.72, 14.88, 15.78 | 16.74, 18.46, 19.46, 15.09, 16.59, 17.34 |
| text | 15.08, 14.19, 13.12, 10.57, 12.38, 13.12 | 12.74, 14.05, 14.81, 11.49, 12.63, 13.20 |
| muted | 6.43, 6.05, 5.59, 4.51, 5.28, 5.59 | 5.07, 5.59, 5.90, 4.57, 5.03, 5.25 |
| danger | 6.98, 6.56, 6.07, 4.89, 5.72, 6.07 | 5.66, 6.24, 6.57, 5.10, 5.61, 5.86 |
| key hint on its key | 6.86 | 6.17 |

| Accent | Label on fill | Dark bar on canvas, selection | Light bar on canvas, selection |
| --- | --- | --- | --- |
| Orange | 5.18 (white on `#c2410c`) | 7.01, 5.23 | 3.90, 3.19 |
| Amber | 8.76 (ink on `#f59e0b`) | 10.96, 8.17 | 3.95, 3.23 |
| Emerald | 7.42 (ink on `#10b981`) | 9.51, 7.09 | 4.14, 3.39 |
| Cyan | 7.75 (ink on `#06b6d4`) | 10.12, 7.54 | 4.37, 3.58 |

Changed for light: the bars were `#ea580c`, `#d97706`, `#059669`, `#0891b2`, at 2.47 to 2.92 on the selection gray and amber at 2.74 on the frame. They are now `#dc4d06`, `#c2620a`, `#058a5f`, `#0a7fa0`. Danger was `#c8281e` at 4.31 on the selection gray and is now `#b42318`. Dark mode needed no change. The light amber, emerald and cyan fills sit at 2.0 to 2.4 against the light canvas; their labels pass, and the switch shows its state by the knob's side as well as the color.

## Screenshots

In `docs/evidence/m06/`, not tracked by Git:

| File | Shows |
| --- | --- |
| `{dark,light}-{orange,amber,emerald,cyan}-picker.png` | The picker at 440x540 with volumes, home and three recent folders |
| `{dark,light}-{orange,amber,emerald,cyan}-settings.png` | The settings window at 540x452, the accent control focused |
| `{dark,light}-{orange,amber,emerald,cyan}-scan.png` | `capacity` at 1100x700, three columns |
| `dark-720-scan.png`, `light-720-scan.png` | The same at 720x420 |
| `picker-mounted-dark.png`, `picker-unmounted-dark.png`, `volume-image-dark.png` | The disk image in the picker, its scan, and the picker after detaching |
| `picker-error.png` | A typed path that doesn't exist |
| `access-hint-dark-1100.png`, `access-hint-dark-720.png`, `access-hint-light-1100.png` | The Full Disk Access strip |

## Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass: 23 app tests, among them preferences (round trip, defaults, bad file), recents order, relative time, volume figures, typed path expansion, mounted volumes, and the contrast test with the new pairs |

## Binary size

The release binary grew from 23,882,936 bytes (`ee94f33`) to 30,405,608 bytes. A probe build of `ee94f33` with nothing added but one gpui-component `Input` was 29,856,344 bytes, so the text field accounts for 6.0 MB and the rest of this milestone for 0.5 MB. Milestone 07 needs text fields too (filter, find, go to path, palette), so the cost comes once for the first milestone that uses `Input`. This goes to Mike with decision 0009.

## Not verified

- **A real drag and drop.** The picker takes dropped folders through gpui's `ExternalPaths`, which the Finder drag fills. No drag was made: the control channel can't create one, and a synthetic drag would need another app as its source.
- **The buttons on the Full Disk Access strip** were not clicked: the control channel only presses keys and the strip has no keyboard path. The URL was opened with `open`, and "Don't show again" was checked through the preference it sets.
- **Keys typed on a physical keyboard**, and the mouse: clicking a picker row scans it, clicking a segment, swatch or switch changes it.
- **NSWorkspace mount notifications** were not used: the picker reads the volumes every two seconds while it is open, which the brief allowed.
- **The startup volume's name**: this machine names it "System", which is what Finder shows here.
