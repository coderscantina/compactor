# Status

Updated 2026-12-09. Read by agents at the start of a thread; rewrite it before handing back. The repo folder is now `~/Development/products/compactor` (was `sweeper`), and the T3 project is named compactor.

## Branches

- `main`: two commits ahead of `origin/main`, not pushed. `db8c863` stops scans from downloading cloud-only (dataless) folders and makes `Scan::drop` detach instead of joining, which caused the UI hangs in the 26.11.29 reports. `6078b0b` runs Quick Look's panel calls on the main queue, which caused the Dec 1 abort. Checks pass; Quick Look was not tried on screen. Next: a patch release once Mike agrees.
- `t3/scan-performance-memory` in the worktree `~/.t3/worktrees/compactor/t3-2d7dd65a-85414164cb664951`: a Gemini 4 Neon agent is working on scan speed and memory footprint (it may commit to `perf/scan-and-memory`), with its own target dir `~/.cache/compactor-target-perf`. Review it, then ask Mike before merging; remove the worktree and target dir afterwards.

## Outside this repo

- `coderscantina/homebrew-tap` on GitHub: the Compactor cask (26.11.29), druck and pr0be formulae and a Shot Studio cask stub, pushed from `../homebrew-tap`. The repo is private, so `brew install coderscantina/tap/compactor` doesn't work until Mike makes it public.
- Mike's Trash holds `old-video.mov`, 80 MB of random bytes from the milestone 10 demo. Safe to empty.
- Released binaries are stripped and no dSYM is kept, so crash reports can't be symbolicated. Follow-up: have `scripts/bundle.sh` keep one per release.

## Uncommitted work

None on `main`. `dist/` (ignored) holds the released 26.11.29 app and DMGs.

## Running

Nothing.

## Not checked before the release

- The root helper's checks as root (password prompt, cancel, switch-off): [the helper evidence](evidence/m08-root-helper.md#steps-for-mike).
- The DMG on a second Mac.
- Scrolling locked to one axis was checked with synthetic scroll events, not on a real trackpad.
- The dialog, backdrop and tooltip drawn by `src/root.rs` (from `perf/binary-size`) on screen.
- Milestone 10: a non-zero snapshot count in the app, the helper path (no dates or clone ids there), light mode.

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
