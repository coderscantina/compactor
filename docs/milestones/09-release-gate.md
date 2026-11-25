# Milestone 09: release gate

## Outcome

A signed and notarized Compactor can be downloaded from GitHub Releases or installed with Homebrew, tells the user when a newer release exists, and meets its targets on the reference machine.

## Dependencies and ownership

Requires 01 to 08. Core owns `scripts/`, `packaging/`, `.github/workflows/`, `release.sh` and the README. Decisions: [0007](../decisions/0007-mit-distribution-and-update-notice.md), [0008](../decisions/0008-performance-bar-against-gui-apps.md).

## Work

1. The bundle script: a universal `Compactor.app` with the icon, `Info.plist`, entitlements, the helper and its launchd plist. Adapt Shot Studio's scripts.
2. An app icon. It must not resemble OmniDiskSweeper's. Bring options to Mike.
3. Sign with the Developer ID and the hardened runtime, notarize and staple, and build the DMG. The release workflow uses the organisation secrets Shot Studio uses.
4. `release.sh` and the changelog flow from Shot Studio, with the version scheme Mike settles.
5. The Homebrew cask.
6. The update notice: one request to the latest release at most once a day, a quiet notice with a link, the switch in settings. No request when it is off.
7. Third-party license notices in the bundle.
8. The README: what it is, screenshots in dark, install, the shortcut list, the rules file, permissions and the helper explained plainly, how it compares in the benchmark.
9. The full pass on the reference machine: the benchmark against the adopted and confirmed [targets](../technical-briefing.md#targets), binary and DMG size, memory during a scan of the real home folder, and every milestone's acceptance criteria once more on the release build.
10. A walk through the whole app with the keyboard only, in dark and light.

## Amended for 1.0 by Mike on 2026-11-25

- Signing and notarizing run on Mike's Mac through `scripts/bundle.sh` with a `notarytool` keychain profile. The CI release workflow comes after 1.0.
- The benchmark compares against the adopted targets only, no other apps.
- The tap is the shared `coderscantina/homebrew-tap`, which also carries druck, pr0be and a Shot Studio cask stub.
- The DMG check runs on a second Apple Silicon Mac, Intel through Rosetta. The hands-on pass with a physical trackpad and keyboard is skipped for 1.0. The keyboard walk runs through the control channel.
- The icon is an abstract compression mark; options go to Mike to rate.

## Acceptance criteria

- A DMG downloaded on another Mac opens without a Gatekeeper warning, on Apple Silicon and on Intel or under Rosetta.
- `spctl` and `stapler validate` pass on the app and the DMG.
- The cask installs and uninstalls the app, and the uninstall removes the helper registration.
- The update notice appears against a test release and no request is made when the check is off, shown with a network capture.
- Every adopted and confirmed target is met, with the numbers in the report.
- The keyboard walk completes with no action that needs a pointer.

## Evidence and handoff

Report in `evidence/m09-release-gate.md`, screenshots in `evidence/m09/`. Publishing the release, pushing the tag and the cask are Mike's go.
