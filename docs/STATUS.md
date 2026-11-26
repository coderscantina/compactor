# Status

Updated 2026-11-26. Compactor 26.11.26 is released: `main` and the tag `v26.11.26` are pushed, and the notarized DMG is on [GitHub Releases](https://github.com/coderscantina/compactor/releases/tag/v26.11.26). Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: pushed, at the release plus this status note.
- No other branches or worktrees.

## Outside this repo

- `coderscantina/homebrew-tap` on GitHub: the Compactor cask (26.11.26), druck and pr0be formulae and a Shot Studio cask stub, pushed from `../homebrew-tap`. The repo is private, so `brew install coderscantina/tap/compactor` doesn't work until Mike makes it public.

## Uncommitted work

None. `dist/` (ignored) holds the released `Compactor.app` and `Compactor-26.11.26.dmg`. The notary profile `compactor` is in Mike's keychain for the next `./release.sh --keychain-profile=compactor`.

## Running

Nothing.

## Not checked before the release

- The root helper's checks as root (password prompt, cancel, switch-off): [the helper evidence](evidence/m08-root-helper.md#steps-for-mike).
- The DMG on a second Mac.
- Scrolling locked to one axis was checked with synthetic scroll events, not on a real trackpad.

## Known findings

- The root helper row in settings was only seen as "Not part of this build"; a build with the helper may render it taller.
- At the minimum column width of 160 px the row's fixed parts are wider than the column, so the size cell clips.
- At the default 252 px longer rule labels shorten ("Rust bui…").
- The CI release workflow is planned after 1.0 (0007).
