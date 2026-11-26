# Technical briefing

Revision 1, agreed with Mike on 2026-11-25. Nothing described here is built or measured yet.

## Product contract

**Audience**: Mac users who are out of disk space, developers first. They want to see the biggest things quickly and remove them without leaving the keyboard.

**Runtime shape**: one GUI app, `Compactor.app`, with the binary `compactor`. `compactor <path>` opens a scan window already scanning that path. An optional root helper is installed on demand. There is no daemon, no menu bar item and no background work when no window is open.

### The first release includes

- **Drive picker**: a window listing mounted volumes with used and free bars, the home folder and recently scanned folders. Enter starts a scan. A typed path or a dropped folder works too.
- **Scan windows**: one window per scan, several at once. Each has its own basket.
- **Columns**: Miller columns sorted by size, largest first, with a proportional bar per row. Size is the only sort order. See [0005](decisions/0005-columns-picker-and-windows.md).
- **Streaming scan**: rows appear and grow while the scan runs. Scans are fresh every time and held in memory. See [0001](decisions/0001-macos-only-fresh-scan-in-memory.md).
- **Sizes**: space on disk by default, one key toggles every number to logical size. Hard links and full APFS clones count once. See the [scan model](contracts/scan-model.md) and [0011](decisions/0011-clones-dates-and-the-largest-files-lens.md).
- **Hidden space**: the volume header shows used, free and purgeable. The root column has a row for space the scan could not account for, which counts the volume's local snapshots.
- **Permissions**: the scan reads what it can and marks blocked folders with a lock. A hint offers Full Disk Access and, for folders that still can't be read, the root helper. See [0003](decisions/0003-permissions-and-root-helper.md).
- **Rescan**: the selected subtree, folder or item can be rescanned by hand, and so can the whole window.
- **Basket**: Space marks an item. An always visible panel on the right lists the marked items. It previews the change (what is removed, where it goes, how much is freed, what changed in the last 7 days, what shares blocks with files outside the basket) and has an Apply button. The result shows the free space measured before and after. Closing a window with an unapplied basket shows a notice. See [0004](decisions/0004-staging-basket-with-preview-and-apply.md).
- **Deletion log**: off by default. When on, every Apply writes a line per item to `deletions.log` beside the preferences, at most 2 MB.
- **Reclaimable hints**: recognised folders (`node_modules`, Rust `target`, Xcode DerivedData, package caches, folders tagged with `CACHEDIR.TAG` and the like) get a tag. A flat lens lists every match by size with the total and when each last changed. Rules are built in, can be extended in a TOML file and switched off there. See [rules](contracts/rules.md).
- **Largest files**: a second lens lists the 1,000 largest files outside reclaimable folders, with their age and a filter for old ones.
- **Simulators**: the UUID folders of the iOS simulators show their device's name and OS.
- **Finding**: a filter on the current column, go to path, and a fuzzy find across the whole scan.
- **Actions**: reveal in Finder, open in terminal, Quick Look, copy path, copy a text summary of the current column.
- **Command palette**: lists every action with its shortcut.
- **Appearance**: dark and light, following the system, with accent presets.
- **Update notice**: a check against the latest release at most once a day, which can be switched off.

### Out of scope for the first release

Treemap or sunburst views, saved scans and diffs between scans, live updates from FSEvents, listing or deleting Time Machine snapshots, duplicate detection, app uninstalling, a TUI or headless output, Linux and Windows, an in-app updater, telemetry and crash reporting, languages other than English.

## Architecture

**Stack**: Rust, edition 2024, a Cargo workspace. gpui from the `gpui-pre` crates.io snapshot, the pin Shot Studio uses. `gpui-component` supplies the standard widgets, see [0009](decisions/0009-gpui-component-for-standard-widgets.md). Milestone 01 pins the toolchain and every version in `Cargo.toml` and [sources/manifest.json](../sources/manifest.json).

**Crates**:

| Crate | Holds |
| --- | --- |
| `compactor-scan` | Directory traversal, the entry tree, size accounting, rescans, rule matching. No UI, no deleting |
| `compactor-helper` | The root helper binary and the request types it shares with the app |
| `compactor-app` | The gpui app: picker, scan windows, basket, palette, settings, trash and delete calls, the helper client |

**Process model**: the app process owns all windows. Each scan runs on background threads and sends batches of results to its window, which redraws at most once per frame. The helper is a separate launchd daemon running as root, started on demand, reached over XPC, and idle when no request is in flight.

**Scanning**: directories are read with `getattrlistbulk`, which returns names, types, sizes and link counts for a whole directory per call. Traversal is parallel across directories. A scan stays on the volume it started on and lists symlinks without following them.

**Patterns taken from Shot Studio**:

| Pattern | How Compactor applies it |
| --- | --- |
| Workspace with pinned gpui | Same pins and the same one-line comment per deliberate pin |
| Logic in a headless crate | `compactor-scan` has no gpui dependency and is tested without a window |
| Bundle, sign and notarize scripts | Copied and adapted for one app plus an embedded helper |
| Generated fixtures only | A generator builds test trees. No listing of a real disk is committed |
| Community file set | README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG, `.github` templates and workflows |

## Data and compatibility

- **Scan data** is never written to disk.
- **Preferences** live in one small file under `~/Library/Application Support/com.coderscantina.compactor/`: recent folders, theme, accent, size mode, update check, terminal app.
- **User rules** live in `~/.config/compactor/rules.toml`. The format is a public contract once released, see [rules](contracts/rules.md).
- Nothing is imported from OmniDiskSweeper. There are no URLs or APIs to keep working.

## Security and privacy

- No telemetry and no crash reporting. The only network request is the daily release check, which sends nothing about the user or the disk.
- The app is not sandboxed, because it must read the whole disk. It is signed with the Developer ID and notarized, with the hardened runtime.
- The root helper is the sensitive part. It answers two requests, checks the caller's code signature on every connection, and refuses protected paths. The [helper protocol](contracts/helper-protocol.md) owns the details.
- File names and paths from a scan never leave the machine and never go into logs that are shared, evidence reports or commits.
- Signing secrets live in the keychain and in the coderscantina organisation secrets. They are never committed.

## Targets

**Reference machine**: MacBook Pro, Apple M1 Pro, 10 cores, 32 GB, internal APFS SSD, macOS 27.

- **Adopted**: first rows on screen within 100 ms of starting a scan, at most 100 MB resident memory per million entries, scrolling and navigation at the display's refresh rate while a scan runs, and at most 20 MB for the stripped app binary (Apple Silicon only). See [0008](decisions/0008-performance-bar-against-gui-apps.md).

## Release

- **License**: MIT.
- **Distribution**: a signed and notarized DMG on GitHub Releases at `coderscantina/compactor`, for Apple Silicon only, and a Homebrew cask in the coderscantina tap. Not published to crates.io. See [0007](decisions/0007-mit-distribution-and-update-notice.md).
- **Minimum system**: macOS 14.
- **Versioning**: calendar versions `YY.M.D`, tagged `vYY.M.D` (`v26.11.26`). A second release on the same day is `YY.M.D-N`.
