# Helper protocol

This contract owns what the root helper may do. It is the only part of Compactor that runs with more rights than the user, so the list of requests is closed: adding one, or loosening a check, is Mike's decision. Background in [0003](../decisions/0003-permissions-and-root-helper.md).

## Lifecycle

- The helper is a launchd daemon inside the app bundle, registered with `SMAppService`. Nothing is registered at first launch.
- The app offers it when a scan ends with blocked directories that Full Disk Access doesn't explain, or when a basket holds items the user can't remove. Enabling it shows one system admin prompt.
- The app registers it only when its bundle's real path is inside `/Applications`: not translocated, not on a disk image, not in a build folder. Elsewhere the offer strip and settings say "Move Compactor to the Applications folder to enable the helper", and the switch can only turn it off.
- launchd starts the helper when the app connects and the helper exits 10 seconds after its last request.
- The plist sets a `SpawnConstraint` on the team id, the identifier `com.coderscantina.compactor.helper` and the helper's cdhash per architecture (`cdhash` with `$in`, written by `scripts/bundle.sh` after signing the helper and before sealing the app), so launchd never runs another binary swapped into the bundle, an older signed helper included.
- Settings has a switch that unregisters it. Deleting the app leaves nothing running.
- As root, the helper writes the delete right `com.coderscantina.compactor.delete` into the authorization database with `AuthorizationRightSet` on the first delete of each run, over whatever is there: `config.add.` lets any process add a right, so one added earlier by someone else can't stand. Switching the helper off removes the right with `AuthorizationRightRemove`, which asks for an admin password; if that prompt is cancelled the right stays, and it only ever asks for a password.

## Trust

- The helper accepts a connection only from a process whose code signature satisfies the app's Developer ID requirement, the one `codesign -d -r-` prints for the bundled app: `identifier "com.coderscantina.compactor" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] exists and certificate leaf[field.1.2.840.113635.100.6.1.13] exists and certificate leaf[subject.OU] = "3XA3ND2F7P"`. It sets this requirement on every new connection before resuming it (`xpc_connection_set_peer_code_signing_requirement`), so XPC drops messages from any other process, and checks each message again by its audit token (`SecCodeCreateWithXPCMessage`, `SecCodeCheckValidity`) before reading it.
- After the requirement, each message's sender must be signed with the hardened runtime (`kSecCodeSignatureRuntime` in its signing flags) and without the entitlements `com.apple.security.get-task-allow`, `com.apple.security.cs.disable-library-validation` and `com.apple.security.cs.allow-dyld-environment-variables`.
- Version floor: the app's `CFBundleVersion`, from the signing information's Info.plist, must be at least `MIN_CLIENT_VERSION` in `crates/compactor-helper/src/trust.rs`. The constant is raised to the new version whenever a release fixes a security bug on the app's side, so an older signed copy of the app can't use a newer helper. It must never be above the version being bundled; a unit test checks the workspace version passes it.
- A failed check of the code cancels the connection.
- Administrators only: the helper reads the sender's effective user id from the message's audit token (`xpc_dictionary_get_audit_token`, `audit_token_to_euid`) and answers any request with "not an administrator" unless that user is a member of the group `admin`, by the user's own groups (`getgrouplist`). The app shows "The helper only works for administrators".
- An admin password per Apply ([0010](../decisions/0010-authorization-prompt-for-helper-deletes.md)): before an Apply that holds helper items, and before anything in it is removed, the app calls `AuthorizationCreate` and `AuthorizationCopyRights` for the delete right with `kAuthorizationFlagInteractionAllowed | kAuthorizationFlagExtendRights | kAuthorizationFlagPreAuthorize`, and macOS shows its own password or Touch ID prompt. Every delete request of that Apply carries the authorization's `AuthorizationExternalForm`. The helper turns it back with `AuthorizationCreateFromExternalForm`, calls `AuthorizationCopyRights` for the right with `kAuthorizationFlagExtendRights` and without interaction, frees its reference after the request without destroying the rights, and refuses the whole delete with "unauthorized" unless the right is in the database as the helper wrote it and the check passes. The app frees its authorization with `kAuthorizationFlagDestroyRights` when the Apply ends, so a form works for one Apply only. Read directory needs none of this.
- The right's rule is a class `user` rule for the group `admin` with `authenticate-user`, `shared` false, `allow-root` false, `session-owner` false and no `timeout`: `authenticate-admin`, but not shared and without its timeout of 0. Not shared, the credential stays in the app's one authorization and no other process of the session gets it; without a timeout the helper's check passes on the credential the app's prompt got, and the next Apply's new authorization asks again. `allow-root` false matters because the helper itself runs as root. The prompt reads "Compactor wants to delete items that belong to the system or other users."
- The app checks the helper the same way, with the identifier `com.coderscantina.compactor.helper` and the same hardened runtime and entitlement checks: the requirement on its connection and the audit token of each reply.
- The team id is one constant in `crates/compactor-helper/src/trust.rs`, repeated in the helper's plist. The helper's `test-trust` feature swaps both identifiers for `com.coderscantina.compactor.test` and `com.coderscantina.compactor.helper.test`, and the delete right for `system.burn`, a class `allow` right every Mac has, so the trust test gets it without a password and never writes the authorization database; it is for the trust test only; `scripts/bundle.sh` refuses a binary that has it, and nothing but `bundle.sh` signs with the production identifiers.
- Every request carries absolute paths. The helper rejects relative paths and paths with `.`, `..` or empty components. A name a directory listing returns that is empty, `.`, `..` or holds `/` or NUL is left out of a read and refuses the delete of its folder.

## Requests

### Read directory

Input: one absolute directory path. Output: the same per-entry attributes the scanner reads itself (name, kind, both sizes, link count, file id, device), for that one directory, not recursive. The scanner calls it for each blocked directory and walks on from there.

It reads metadata only. It never returns file contents. The directory is opened from `/` one component at a time without following symlinks, so a path through a symlink is refused.

### Delete

Input: the external form of the app's authorization for this Apply, and a list of absolute paths that the user applied in the basket. Output: per path, removed or the error, or "unauthorized" with nothing removed when the authorization doesn't hold the delete right.

- One password prompt per Apply, none for an Apply without helper items. Cancelling it, or failing it, leaves the helper's items in the basket with "No administrator's password was given"; the user's own items in the same Apply go as they would without them.

- Deleting through the helper is always permanent. The basket preview says so for these items.
- The parent directory is opened from `/` one component at a time with `O_NOFOLLOW | O_DIRECTORY`. A symlink anywhere in the path refuses the delete.
- The refused list is checked twice: by spelling, ignoring ASCII case, before anything is opened, and by device and inode of `/`, every directory on the way and the target after the walk. The second check catches every other spelling the file system accepts: firmlinks such as `/System/Volumes/Data/Users`, Unicode case folding such as `/ſystem`, normalization.
- It does not follow symlinks: a symlink is removed as a link, and a directory is walked with no-follow opens so a swapped link can't redirect the delete. Each child directory must still have the device and inode the listing reported, or it is left and reported.
- It stays on the volume of each path: a child on another device or with a mount status is left and reported, and a target that is a mount point is refused.
- It goes on past a failed entry and reports the first failure for the path.

### Refused paths

A tree refuses itself and everything in it. An "itself" entry refuses only that path; its contents may go unless a tree covers them. Every ancestor of an entry of either kind is refused itself.

| Kind | Paths |
| --- | --- |
| Tree | `/System` (and with it every `/System/Volumes/Data/...` spelling), `/usr` except inside `/usr/local`, `/bin`, `/sbin`, `/private/etc`, `/etc`, `/cores`, `/dev`; in `/private/var` (and `/var`): `db`, `audit`, `at`, `vm`, `root`; in `/Library`: `Apple`, `LaunchDaemons`, `LaunchAgents`, `PrivilegedHelperTools`, `Preferences`, `Keychains`, `Security`, `Extensions`, `SystemExtensions`, `StartupItems`, `Managed Preferences`; the calling app's bundle, the helper's own bundle |
| Itself | `/`, `/Applications`, `/Users`, `/Users/Shared`, `/Library`, `/Library/Caches`, `/Library/Application Support`, `/private`, `/Volumes`, `/usr/local`, `/private/var`, `/var`, `/private/var/folders`, `/var/folders` and every directory in its first two levels (the per-user temporary folders), `/private/tmp`, `/tmp`, `/opt`, every home directory the directory services list, every directory right inside `/Users`, every mount point `getmntinfo_r_np` lists |

The list is built for each delete request, so a volume mounted, a user added or a temporary folder made since the helper started counts. The calling app's bundle comes from its code signature, not from the request.

### Limits

A request body is at most 4 MB, a delete at most 4096 paths, a path at most 16 KB. A body that doesn't decode within these limits gets a "malformed" reply. The app waits 30 seconds for a directory and 15 minutes for one delete before it reports the helper as not answering.

## Versioning

App and helper ship in one bundle and are updated together. A request carries a protocol version, and a helper that sees a version it doesn't know answers with an error that makes the app offer to re-register it.

A message is an XPC dictionary with `version` (uint64, now 3) and `body` (data). The body is a tag byte and the fields in order: integers little endian, a byte string as a `u32` length and its bytes, a list as a `u32` count and its items. A delete is the tag, the 32 bytes of the external form, then the paths. `crates/compactor-helper/src/protocol.rs` owns the encoding. Version 2 added "not an administrator", version 3 the delete's authorization and "unauthorized"; a helper registered from an older bundle answers "unknown version" and settings asks to switch it off and on.
