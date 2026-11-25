# Milestone 08: root helper

## Outcome

When a scan can't read folders that belong to root or other users, the user can enable a helper with one admin prompt. Those folders then show their sizes, and marked items the user couldn't remove are deleted on Apply.

## Dependencies and ownership

Requires 02 for the blocked-directory seam and 04 for the delete path. Platform owns `crates/compactor-helper`, the helper client in the app and `docs/contracts/helper-protocol.md`. Decision: [0003](../decisions/0003-permissions-and-root-helper.md).

Registering the helper asks for an admin password. Build and test everything that doesn't need it, then hand the registration steps to Mike. Never register it on his machine without his go.

## Work

1. The helper binary: an XPC listener run by launchd, with the two requests of the [protocol](../contracts/helper-protocol.md).
2. The signature check on every connection, by audit token, against the identifier and team requirement. The app checks the helper the same way.
3. Read directory: the same attributes the scanner reads, for one directory.
4. Delete: the refused paths, no-follow traversal, staying on the volume, a per-path result. Complete the refused list and test each entry.
5. Idle exit, and the protocol version check.
6. Registration through `SMAppService` from the bundle, the offer in the scan window, and the switch in settings that unregisters it.
7. The scanner reads blocked directories through the helper once it is enabled. A rescan of a blocked folder fills it in.
8. The basket preview marks helper items as permanent, and Apply routes them to the helper.
9. Bundle layout: the helper and its launchd plist inside the app, signed with the hardened runtime. Coordinate with milestone 09's bundle script.
10. A threat review of the helper by a separate agent before the milestone closes: this change is security sensitive, so a review is warranted. Fix what it finds or bring it to Mike.

## Acceptance criteria

- Unit tests run the request handlers as an ordinary user on generated trees: every refused path is refused, a symlink swapped in for a directory is not followed, relative paths are rejected.
- A connection from a binary with a different signature is rejected. Shown with an unsigned test client.
- With the helper enabled (Mike's go), a scan of a root-owned test folder shows its size, and applying a basket with a root-owned generated file removes it.
- Switching the helper off in settings leaves no launchd job, shown with `launchctl print`.
- The helper is not running when no request is in flight.
- The review's findings and their outcome are in the report.

## Evidence and handoff

Report in `evidence/m08-root-helper.md`. It states which criteria ran only with Mike's password. Milestone 09 signs and notarizes the bundle with the helper inside.
