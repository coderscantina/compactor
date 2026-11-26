# 0007: MIT, Compactor, a notarized DMG and a cask, an update notice

Status: Adopted by Mike on 2026-11-25, amended on 2026-11-25 for the 1.0 release

## Problem

Name, identifier, license and the release channel have to be fixed before the workspace and the bundle are set up.

## Constraints

- The crate name `compactor` is taken on crates.io by an unrelated library, and compactor.app and compactor.dev are in use. The Homebrew formula and cask names were free on 2026-11-25.
- A small binary is a product requirement.
- The root helper needs a Developer ID signed bundle.

## Choice

- The product is Compactor, MIT licensed. App, binary and repository are `compactor`, at `coderscantina/compactor`. The bundle identifier is `com.coderscantina.compactor`.
- It is not published to crates.io. Workspace crates set `publish = false`.
- Releases are a signed and notarized DMG for Apple Silicon (arm64 only, decided by Mike on 2026-11-26) on GitHub Releases and a Homebrew cask in the coderscantina tap.
- The app checks the latest release at most once a day and shows a quiet notice with a link. The check can be switched off. There is no updater framework.
- No telemetry and no crash reporting.
- Minimum macOS 14. English only.

## Rejected alternatives

- **Sweeper**: too close to OmniDiskSweeper. **Dianoga**: says nothing about what it does and is a Lucasfilm term. **sw33p**: hard to say and search.
- **Publishing as `compactor-app`** for `cargo install`.
- **No update check at all**.
- **Sparkle or another in-app updater**: a framework, an appcast and a second signing key.

## Consequences

- CI signs and notarizes with the organisation secrets Shot Studio and Kessel already use.
- A website and its domain are not decided.
- Versions are calendar versions `YY.M.D` without leading zeros, tagged `vYY.M.D` (`v26.11.26`), as in Mike's other projects, adopted by Mike on 2026-11-25 and 2026-11-26. A second release on the same day is `YY.M.D-N`, shown as `YY.M.D.N` in the app.

## Amendment, 2026-11-25

- 1.0 is signed and notarized on Mike's Mac with `scripts/bundle.sh`, the notary credentials from a `notarytool` keychain profile. The CI release workflow comes after 1.0.
- The tap is `coderscantina/homebrew-tap`, shared by every coderscantina product (`brew install coderscantina/tap/compactor`). Version and sha256 are updated by hand after each release for now.
- The homepage for 1.0 is the GitHub repository. The update check is on by default and has a switch in settings.

## Affected contracts

None. The [technical briefing](../technical-briefing.md#release) owns the release section.
