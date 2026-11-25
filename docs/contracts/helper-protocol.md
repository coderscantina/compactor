# Helper protocol

This contract owns what the root helper may do. It is the only part of Compactor that runs with more rights than the user, so the list of requests is closed: adding one, or loosening a check, is Mike's decision. Background in [0003](../decisions/0003-permissions-and-root-helper.md).

## Lifecycle

- The helper is a launchd daemon inside the app bundle, registered with `SMAppService`. Nothing is registered at first launch.
- The app offers it when a scan ends with blocked directories that Full Disk Access doesn't explain, or when a basket holds items the user can't remove. Enabling it shows one system admin prompt.
- launchd starts the helper when the app connects and the helper exits when it has been idle for a short time.
- Settings has a switch that unregisters it. Deleting the app leaves nothing running.

## Trust

- The helper accepts a connection only from a process whose code signature satisfies: identifier `com.coderscantina.compactor`, signed by the coderscantina Developer ID team. It checks this with the connection's audit token on every connection.
- The app checks the helper's signature the same way before sending a request.
- Every request carries absolute paths. The helper rejects relative paths and paths with `..`.

## Requests

### Read directory

Input: one absolute directory path. Output: the same per-entry attributes the scanner reads itself (name, kind, both sizes, link count, file id, device), for that one directory, not recursive. The scanner calls it for each blocked directory and walks on from there.

It reads metadata only. It never returns file contents.

### Delete

Input: a list of absolute paths that the user applied in the basket. Output: per path, removed or the error.

- Deleting through the helper is always permanent. The basket preview says so for these items.
- The helper refuses the volume root, anything under `/System`, `/usr` (except `/usr/local`), `/bin`, `/sbin`, `/private/var/db`, `/Library/Apple`, and the app bundle of the caller. Milestone 08 completes the list and tests it.
- It does not follow symlinks: a symlink is removed as a link, and a directory is walked with no-follow opens so a swapped link can't redirect the delete.
- It stays on the volume of each path.

## Versioning

App and helper ship in one bundle and are updated together. A request carries a protocol version, and a helper that sees a version it doesn't know answers with an error that makes the app offer to re-register it.
