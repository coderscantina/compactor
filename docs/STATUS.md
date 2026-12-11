# Status

Updated 2026-12-11. Compactor 26.12.11 is released: `main` and the tag `v26.12.11` are pushed, the notarized DMG is on [GitHub Releases](https://github.com/coderscantina/compactor/releases/tag/v26.12.11), the cask points at it and Mike's Mac runs it through Homebrew. It holds the hang fixes (cloud-only folders, `Scan::drop`, Quick Look) and the scan and memory performance work on top of 26.11.29. Read by agents at the start of a thread; rewrite it before handing back. The repo folder is now `~/Development/products/compactor` (was `sweeper`), and the T3 project is named compactor.

## Branches

- `main`: pushed, level with `origin/main`. `perf/scan-and-memory` is merged (`b160e3f`); it and `t3/scan-performance-memory` are deleted. No worktrees.
- Review follow-ups from the perf work, not done: `extra_sizes` only grows until a root rescan, `find.rs` hand-rolls a second chunked vector, `job_waiting` buys little.

## Outside this repo

- `coderscantina/homebrew-tap` on GitHub: the Compactor cask (26.12.11, sha256 `a29008b01d076920e49c04ceda4afc86ae2774d391447667263684fc2fefb2eb`), druck, pr0be and mailroom formulae and a Shot Studio cask stub, pushed from `../homebrew-tap`. The repo is private, so `brew install coderscantina/tap/compactor` doesn't work until Mike makes it public.
- Mike's Trash holds `old-video.mov`, 80 MB of random bytes from the milestone 10 demo. Safe to empty.
- Released binaries are stripped and no dSYM is kept, so crash reports can't be symbolicated. Follow-up: have `scripts/bundle.sh` keep one per release.

## Uncommitted work

None on `main`. `dist/` (ignored) holds the released 26.12.11 app and DMG beside the earlier DMGs.

## Running

Nothing.

## Not checked before the release

- The root helper's checks as root (password prompt, cancel, switch-off): [the helper evidence](evidence/m08-root-helper.md#steps-for-mike).
- The DMG on a second Mac.
- Scrolling locked to one axis was checked with synthetic scroll events, not on a real trackpad.
- The dialog, backdrop and tooltip drawn by `src/root.rs` (from `perf/binary-size`) on screen.
- Milestone 10: a non-zero snapshot count in the app, the helper path (no dates or clone ids there), light mode.
- 26.12.11: Quick Look and the perf build on screen; only tests and the fixture totals cover them.

## Known findings

- From the UX council, left as follow-ups: find shows absolute folder paths while the lens shows them from the scan root, the review's "changed in the last 7 days" note counts lens items, and go to path's offer names the scan root, not the folder a second Enter scans.
- The alerts of `crate::tell` (a folder that can't be scanned, a terminal app that doesn't open, the Trash, a missing deletion log) were not seen on screen: under the control channel the app is never in front.

- Milestone 10 costs about 10% scan time and 12 bytes per entry (about 4 after the scan footprint work); heap per entry is below `main` before milestone 10 since `perf/footprint-2` on folders full of clones, such as pnpm projects ([evidence](evidence/m10-insight-and-rules.md#cost-on-a-real-folder)).
- On FAT32 through FSKit, space on disk reads 512 bytes for a 300 KB file. Same on `main`.
- "Delete from the Trash" fails without Full Disk Access ("Operation not permitted").
- The root helper row in settings was only seen as "Not part of this build"; a build with the helper may render it taller.
- At the minimum column width of 160 px the row's fixed parts are wider than the column, so the size cell clips.
- At the default 252 px longer rule labels shorten ("Rust bui…"), and a simulator's device name shortens ("iPhone 15 P…").
- The CI release workflow is planned after 1.0 (0007).
