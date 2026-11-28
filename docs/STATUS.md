# Status

Updated 2026-11-29. `ux/council` holds five unmerged commits of UX fixes from a council review, see below. Compactor 26.11.27 is released: `main` and the tag `v26.11.27` are pushed, the notarized DMG is on [GitHub Releases](https://github.com/coderscantina/compactor/releases/tag/v26.11.27) and the cask in `coderscantina/homebrew-tap` points at it. It holds milestone 10, the scan footprint work, `perf/footprint-2`, `perf/binary-size` and `perf/footprint-3`. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: pushed, level with `origin/main`.
- `ux/council`: five commits on top of `main`, not pushed, waiting for Mike's go to merge. A council of Claude Opus and GPT Sol scored usability, ease of use, efficiency and UX over five rounds, and each round's findings were fixed. Opus ended at 9.5 / 9.5 / 9.6 / 9.5 in round 5. Sol's last full score is 9.3 / 9.4 / 9.5 / 9.2 in round 5; its two findings from that round are fixed in `b4ed258`, and its round 6 stopped at a usage limit after confirming both fixes, without a score. The rules that came out of it are in [design.md](design.md).
- No worktrees.

## Outside this repo

- `coderscantina/homebrew-tap` on GitHub: the Compactor cask (26.11.27), druck and pr0be formulae and a Shot Studio cask stub, pushed from `../homebrew-tap`. The repo is private, so `brew install coderscantina/tap/compactor` doesn't work until Mike makes it public.
- Mike's Trash holds `old-video.mov`, 80 MB of random bytes from the milestone 10 demo. Safe to empty. The shell has no Full Disk Access, so it couldn't remove it.

## Uncommitted work

None. Milestone 10, see [the brief](milestones/10-insight-and-rules.md) and [the evidence](evidence/m10-insight-and-rules.md): clones counted once, modification times per entry, 17 more built-in rules, the `CACHEDIR.TAG` rule, `[[disable]]`, the largest files lens, the age column, the preview's notes, the measured free space, the deletion log, the snapshot count and the simulator names. Decision [0011](decisions/0011-clones-dates-and-the-largest-files-lens.md). Screenshots in `docs/evidence/m10/` (ignored by Git).

`dist/` (ignored) holds the released `Compactor.app` and `Compactor-26.11.27.dmg`. The notary profile `compactor` is in Mike's keychain for the next `./release.sh --keychain-profile=compactor`.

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
