# Milestone 01: contracts, fixtures and workspace

## Outcome

The repository builds an empty Compactor window, runs its checks in CI, and can generate the test trees every later milestone uses. The pins are settled, so nobody downstream has to choose a gpui version.

## Dependencies and ownership

Requires nothing. Core owns the root `Cargo.toml`, `crates/` skeletons, `fixtures/`, `scripts/`, `.github/`, `sources/manifest.json` and the community files.

## Work

1. Scaffold the workspace after Shot Studio (pinned in [sources/manifest.json](../../sources/manifest.json)): edition 2024, resolver 3, `publish = false`, MIT, shared dependencies in `[workspace.dependencies]`, the three crates from the [briefing](../technical-briefing.md#architecture).
2. Pin gpui. Try the newest gpui and gpui-component pair that builds together, fall back to Shot Studio's pins, and record the result in the manifest. Build one release binary with gpui-component and one without, and report both sizes for [0009](../decisions/0009-gpui-component-for-standard-widgets.md).
3. Open an empty window titled Compactor from `compactor-app`, with the bundle identifier `com.coderscantina.compactor` in its `Info.plist`.
4. Write the fixture generator: small trees for correctness (hard links, symlinks, sparse files, an unreadable directory, rule matches with and without siblings, deep nesting, long and unicode names) and a tree of at least one million entries for capacity. Output goes to a cache directory outside the repo.
5. Add format, lint and test commands, write them into the Checks section of `AGENTS.md`, and run them in a CI workflow on macOS.
6. Add the community file set from Shot Studio: LICENSE, README, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG, `.editorconfig`, `.github` templates.
7. Read the three [contracts](../contracts/scan-model.md) against the real platform calls and fix anything that can't be implemented as written. Bring changes of meaning to Mike.

## Acceptance criteria

- A fresh clone builds and the checks pass locally and in CI.
- The app opens a window and quits cleanly.
- The fixture generator produces every tree named above, twice with identical structure.
- The manifest and `Cargo.toml` name the same exact versions.
- The report states the two binary sizes.

## Evidence and handoff

Report in `evidence/m01-contracts-fixtures-and-workspace.md`. Milestone 02 consumes the fixtures and the `compactor-scan` skeleton, milestone 03 the app skeleton.
