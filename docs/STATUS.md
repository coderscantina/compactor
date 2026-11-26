# Status

Updated 2026-11-26. The first release, 26.11.26, is prepared but not cut: `main` holds the release candidate locally, and notarizing waits on Mike's Apple credentials. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: fast-forwarded locally to the release candidate, 97 commits ahead of `origin/main`. Not pushed.
- `integration/release-1.0` and `milestone/v1`: merged into `main`, can be deleted after the push.
- No task branches or worktrees.

## Outside this repo

- `../homebrew-tap`: a local git repo for `coderscantina/homebrew-tap` with the Compactor cask (arm64, version and sha256 filled in after the release), druck and pr0be formulae and a Shot Studio cask stub. `brew style` passes. Not on GitHub yet.

## Uncommitted work

None. `dist/` (ignored) holds a signed, not notarized `Compactor.app` 26.11.26 built before the follow-ups.

## Running

Nothing.

## Release steps left

1. Mike stores the notary credentials once: `xcrun notarytool store-credentials compactor --apple-id <id> --team-id 3XA3ND2F7P --password <app-specific password>`.
2. `./release.sh --keychain-profile=compactor <highlights.md>` on `main`: writes CHANGELOG.md, commits `🔖 release 26.11.26`, tags `v26.11.26` and builds the notarized DMG. The highlights text is in `~/.cache/compactor-release-highlights.md`; the first release takes highlights only.
3. The root checks on that build, with Mike's password: the steps in [the helper evidence](evidence/m08-root-helper.md).
4. `spctl` and `stapler validate` on the app and the DMG, then the DMG on the second Apple Silicon Mac.
5. With Mike's go: `git push --atomic origin HEAD:main refs/tags/v26.11.26`, `gh release create` with the DMG (release.sh prints both), then fill in the cask's version and sha256 and create and push the tap.

## Known findings

- In a tight row the name truncates before its note ("n… Node modules"), the opposite of design.md's rule that a note shrinks first. Seen in the scan window at the default 252 px column width.
- The root helper row in settings was only seen as "Not part of this build"; a build with the helper may render it taller.
