# Status

Updated 2026-11-26, after Mike settled the open decisions and the pre-release work landed: the password prompt per helper Apply (0010), an own text field, the update notice, the four known gaps, fat LTO, notarizing with a keychain profile and the shared Homebrew tap. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: the kickoff doc set and the community files, pushed to `origin` (github.com/coderscantina/compactor).
- `milestone/v1`: milestones 01 to 08, the bundle part of 09, the scan window redesign and round 3. Not pushed.
- `integration/release-1.0`: `milestone/v1` plus the decisions of 2026-11-25 and the pre-release work. Format, all four lint runs and 165 tests pass, `trust.sh` passed 31 checks on the helper branch. Not pushed. Mike holds the merge into `main` and the push until right before the release.
- No task branches and no worktrees are left. The three old scan window variant branches are gone.

## Outside this repo

- `../homebrew-tap`: a local git repo for `coderscantina/homebrew-tap` with the Compactor cask (placeholder version and sha256 until the release), druck and pr0be formulae from their current releases, and a Shot Studio cask stub. `brew style` passes. Not created on GitHub, that waits for Mike's go.

## Uncommitted work

None. `dist/` (ignored) holds `Compactor.app`, universal and signed with the Developer ID, not notarized, and `Compactor-26.11.0.dmg`, built from `integration/release-1.0` at 5f0beb0. Stripped slices: arm64 15.4 MB, x86_64 16.6 MB. `docs/evidence/m09/` holds the update notice screenshots (ignored by git).

## Running

Nothing.

## Waiting on Mike

- Pick the app icon: the current stacked bars or one of three options (press, inward corners, columns). Renders were in the session scratchpad.
- Create and push `coderscantina/homebrew-tap` from `../homebrew-tap`.
- Store the notary credentials once: `xcrun notarytool store-credentials <name>`, then `scripts/bundle.sh --universal --notarize --keychain-profile=<name>`.
- The root checks during the release pass: the steps in [the helper evidence](evidence/m08-root-helper.md), now with the password prompt, cancel and switch-off.

## Next

1. Swap in the chosen icon and rebundle with `--skip-build`.
2. Release gate remainder ([09](milestones/09-release-gate.md)): `release.sh` and the changelog flow, the benchmark against the targets on the release build, the keyboard walk through the control channel, every milestone's criteria once more, the root checks, notarizing, the DMG on the second Apple Silicon Mac, then merge, push, tag and fill in the cask.
3. Small follow-ups: the text field's colors into `theme.rs`, gpui-component's unused `input` key bindings, the settings window clipping the root helper row.
