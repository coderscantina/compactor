# Status

Updated 2026-11-26. Release 26.11.26 is cut and notarized locally: `main` holds `🔖 release 26.11.26`, tagged `v26.11.26`, with the scan window fixes from Mike's review of the first cut (scrolling locked to one axis, the volume name in the breadcrumb, dimmer sizes, rule tags as badges). The root checks and the push wait on Mike. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: the release commit and tag `v26.11.26`, ahead of `origin/main`. Neither is pushed.
- `integration/release-1.0` and `milestone/v1`: merged into `main`, delete after the push.
- No task branches or worktrees.

## Outside this repo

- `../homebrew-tap`: a local git repo for `coderscantina/homebrew-tap` with the Compactor cask (arm64, 26.11.26 with the DMG's sha256 fc17f4dd…), druck and pr0be formulae and a Shot Studio cask stub. `brew style` passes. Not on GitHub yet.

## Uncommitted work

None. `dist/` (ignored) holds the release: `Compactor.app` and `Compactor-26.11.26.dmg`, notarized and stapled; `spctl` accepts both. The notary profile `compactor` is in Mike's keychain. The highlights for the release notes are in `~/.cache/compactor-release-highlights.md`.

## Running

Nothing.

## Release steps left

1. The root checks on `dist/Compactor.app`, with Mike's password: the steps in [the helper evidence](evidence/m08-root-helper.md#steps-for-mike), using the release build instead of step 1's bundle.
2. The DMG on the second Apple Silicon Mac.
3. With Mike's go: `git push --atomic origin HEAD:main refs/tags/v26.11.26`, then `gh release create v26.11.26 dist/Compactor-26.11.26.dmg --repo coderscantina/compactor --title 26.11.26` with the 26.11.26 section of CHANGELOG.md as notes, then create and push `coderscantina/homebrew-tap` from `../homebrew-tap`.

## Known findings

- The root helper row in settings was only seen as "Not part of this build"; a build with the helper may render it taller.
- At the minimum column width of 160 px the row's fixed parts are wider than the column, so the size cell clips.
- Scrolling was locked to one axis and checked with synthetic scroll events, not on a real trackpad.
