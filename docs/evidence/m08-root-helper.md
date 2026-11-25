# Milestone 08 evidence: root helper

Recorded 2026-11-25 on branch `t3/implement-root-helper`, based on `0446961` (milestones 04 and 05 merged). The source revision is the commit that adds this report.

## Machine and versions

- MacBook Pro, Apple M1 Pro, 32 GB, internal APFS SSD, macOS 27.0.1 (26A434).
- Rust 1.100.0, `block2 0.6.2` and `objc2 0.6.5`, the versions gpui already builds. No new crate in `Cargo.lock` besides `compactor-helper` itself.
- `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-helper`. Other agents built on the machine at the same time.

## Safety

- Nothing was registered with `SMAppService`, nothing ran as root, no `sudo`. The only launchd jobs were per-user jobs in `gui/501` under a private test label, booted out at the end of each run (`launchctl list | grep compactor` printed nothing afterwards).
- Every delete ran as the ordinary user on trees generated in a fresh temp directory. The only other paths given to the delete handler were protected paths, to show they are refused; the handler refuses them before opening anything below `/`.
- The screenshots show a generated tree in the session's scratch folder, no real listing.

## What was built

- `crates/compactor-helper`: the library holds the protocol and its encoding (`protocol.rs`), the libxpc calls (`xpc.rs`), the signature checks (`trust.rs`) and the app's client (`client.rs`). The binary holds the listener with idle exit (`main.rs`), the path checks and refused list (`paths.rs`) and the delete walk (`delete.rs`).
- `compactor_scan::read_dir_at`: the scanner's `getattrlistbulk` read of one open directory, made public as the smallest seam for the helper's read.
- `crates/compactor-app/src/helper_client.rs`: registration through `SMAppService.daemon(plistName:)`, the `DirSource` for blocked folders, the basket's delete closure, the offer strip and the "Root helper" settings section.
- `packaging/macos/com.coderscantina.compactor.helper.plist`: adds a `SpawnConstraint` on the team id and the helper's identifier.
- `scripts/bundle.sh`: builds `compactor-helper` with the app.

## Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | Pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass |
| `cargo test --workspace` | Pass, 104 tests |
| `crates/compactor-helper/tests/trust.sh` | Pass, 17 checks, see below |
| `shellcheck` on `trust.sh` and `bundle.sh` | Pass |
| `scripts/bundle.sh --sign` and `codesign --verify --deep --strict` | Pass, see below |

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| Unit tests run the request handlers as an ordinary user on generated trees: every refused path is refused, a symlink swapped in for a directory is not followed, relative paths are rejected | Pass. `paths::tests::every_refused_path_is_refused_in_every_spelling` checks each tree and "itself" entry, the `/System/Volumes/Data/...` firmlink spellings of `/Users`, `/Library`, `/private/var/db`, `/usr/local`, `/Applications` and the user's home, upper and lower case spellings, and the symlinked spellings `/etc`, `/var`, `/tmp`. `a_unicode_case_variant_cant_reach_a_tree`: `/ſystem/Library` (U+017F) resolves to `/System/Library` on APFS, passes the spelling check and is refused by identity. `ancestors_of_protected_paths_and_the_callers_bundle_are_refused`. `delete::tests::a_folder_swapped_for_a_link_during_the_walk_is_not_followed` swaps a listed folder for a link to another folder, then for a new folder: the walk refuses both and the other folder's file survives the delete. `a_symlink_is_removed_as_a_link`, `a_symlink_in_the_parent_path_refuses_the_delete`, `relative_and_dotted_paths_are_rejected`, `a_delete_never_crosses_into_a_mounted_volume` (an `hdiutil` APFS image mounted in the tree: refused up front as an ancestor of a mount point, and with an empty refused list the walk stops at the mount with `EXDEV`, the image's file stays). |
| A connection from a binary with a different signature is rejected. Shown with an unsigned test client | Pass, `trust.sh` below: a linker-signed client, an ad hoc client with the app's identifier and a Developer ID client with another identifier all get no answer, and the helper logs the refusals. A Developer ID client with the app's identifier is answered. |
| With the helper enabled (Mike's go), a scan of a root-owned test folder shows its size, and applying a basket with a root-owned generated file removes it | Waits for Mike's password. The same requests, read directory and delete, ran end to end over XPC through launchd with the helper running as the user (`trust.sh`). |
| Switching the helper off in settings leaves no launchd job, shown with `launchctl print` | Waits for Mike's password. `unregisterAndReturnError:` is written and compiled, not run. |
| The helper is not running when no request is in flight | Pass as the user: `trust.sh` shows the job `running` right after a request, `not running` 12 seconds later, and started again by the next request. As root this waits for Mike. |
| The review's findings and their outcome are in the report | Self-review below, and the separate agent's review with each finding's fix in [Security review and fixes](#security-review-and-fixes). |

## Trust test

`crates/compactor-helper/tests/trust.sh` builds the helper and the `probe` example, signs copies of them, bootstraps the helper as a per-user launchd job under a private Mach service with `--service`, and sends requests from each probe. The deletes run on a tree in a fresh temp directory.

```
ok    linker-signed client: error unavailable
ok    ad hoc client with the app's identifier: error unavailable
ok    Developer ID client with another identifier: error unavailable
ok    the helper logged the refusals: yes
ok    signed client reads: entries 2
ok    signed client deletes a file: deleted
ok    signed client deletes a folder: deleted
ok    the tree is empty: 0
ok    a relative path: failed 22 Not an absolute path
ok    a refused path: failed 1 Refused: a protected system location
ok    helper running after a request: running
ok    idle helper not running: not running
ok    started again on demand: entries 0
ok    helper breaking the spawn constraint: error unavailable
ok      the kernel stopped it: OS_REASON_CODESIGNING
ok    ad hoc helper refused by the client: error untrusted
trust: all checks passed
```

The helper and the signed probe were signed with `Developer ID Application: Michael Wallner (3XA3ND2F7P)` and the hardened runtime, so the requirement under test is the production one. Only the service name differs.

## Bundle

`CARGO_TARGET_DIR=$HOME/.cache/compactor-target-helper scripts/bundle.sh --sign`:

```
Contents/Info.plist
Contents/Library/LaunchDaemons/com.coderscantina.compactor.helper.plist
Contents/MacOS/compactor            31 MB
Contents/MacOS/compactor-helper     655 KB
Contents/PkgInfo
Contents/Resources/AppIcon.icns

$ codesign --verify --deep --strict --verbose=2 dist/Compactor.app
dist/Compactor.app: valid on disk
dist/Compactor.app: satisfies its Designated Requirement

$ codesign -dv --verbose=4 dist/Compactor.app/Contents/MacOS/compactor-helper
Identifier=com.coderscantina.compactor.helper
CodeDirectory v=20500 size=1454 flags=0x10000(runtime) hashes=39+2 location=embedded
Authority=Developer ID Application: Michael Wallner (3XA3ND2F7P)
TeamIdentifier=3XA3ND2F7P

$ codesign -d --entitlements - .../compactor-helper     (none)
$ codesign --verify --strict -R='<HELPER_REQUIREMENT>' .../compactor-helper   helper satisfies it
$ codesign --verify --strict -R='<APP_REQUIREMENT>' dist/Compactor.app        app satisfies it
$ spctl -a -vv dist/Compactor.app
dist/Compactor.app: accepted
source=Developer ID
```

The plist's `BundleProgram` is `Contents/MacOS/compactor-helper`, where the helper is. SMAppService daemons need no `Info.plist` inside the helper: launchd takes the label and program from the bundled plist, and the identifier comes from `codesign --identifier`. No `__info_plist` section was added.

The bundled app launched (`Contents/MacOS/compactor` with the control channel and `COMPACTOR_PREFS_DIR` in the scratch folder), opened one scan window, and was stopped with the pid recorded at launch.

## Screens

The offer strip with a file from a read-only generated folder in the basket, and the settings section, in both appearances and at 1100x700 and 720x420: `m08/offer-*.png`, `m08/settings-*.png`. The settings switch is reached with Tab (the focus ring is on it in `settings-*.png`) and Space or Enter flips it. Nothing was clicked: "Enable the helper" calls `register`.

Found while doing this:

- `SMAppService` reports "not found" for a daemon that was never registered, so the app first hid the offer. The app now treats "not found" as "not registered" when its bundle holds the helper and the plist.
- The basket treated an item inside a folder the user can't open as already gone, so Apply would have skipped exactly the items the helper is for. `fs_ops::access` now returns "Needs the helper" when the item can't be looked up for lack of permission (unit tested in `access_needs_write_on_the_folder`).

## Trust checks as implemented

1. Helper, per connection: `xpc_connection_set_peer_code_signing_requirement(peer, APP_REQUIREMENT)` before `xpc_connection_resume`. A connection where that call fails is cancelled.
2. Helper, per message, before reading it: `SecCodeCreateWithXPCMessage` (the message's audit token) and `SecCodeCheckValidity` against the same requirement. A failure cancels the connection. The same call gives the caller's bundle path for the refused list.
3. App, per connection: the requirement `HELPER_REQUIREMENT` on its connection to the service.
4. App, per reply: `SecCodeCreateWithXPCMessage` and `SecCodeCheckValidity` on the reply, then the reply's protocol version.
5. launchd: the plist's `SpawnConstraint` (team id and identifier). A binary signed otherwise is killed with `OS_REASON_CODESIGNING` before it runs, shown in `trust.sh`.

Both requirements, as first built: `identifier "<id>" and anchor apple generic and certificate leaf[subject.OU] = "3XA3ND2F7P"`, built from one `team!()` constant in `trust.rs`. The security review below tightened them to the Developer ID form.

## Attacker self-review

| Attack | Why it fails, or what changed |
| --- | --- |
| Another local app connects | XPC drops its messages because of the peer requirement, shown with three differently signed clients. A message that got through would still fail the audit token check. |
| A tampered app bundle | A modified `compactor` no longer satisfies its signature: `SecCodeCheckValidity` on the running code fails, and XPC's requirement check fails with it. A tampered helper binary breaks the `SpawnConstraint` and launchd won't run it. **Changed**: the constraint was added after testing showed launchd enforces it for per-user jobs; without it a user-writable `/Applications/Compactor.app` could have had its helper swapped and run as root. A tampered plist breaks the bundle's seal; whether launchd re-reads a changed plist without re-registering is Apple's to enforce. |
| A symlink or hard link swapped during the delete walk | Every open is `openat` with `O_NOFOLLOW` relative to an open directory, so a link swapped in for a folder fails with `ELOOP`, and `unlinkat` never follows the last component. A folder replaced by another folder is refused by its inode. A hard link swapped in for a file only loses that one name, the file's data stays at its other names. Swapping requires write access to the folder, which the attacker could use directly. |
| A path under a refused prefix through a firmlink or other spelling | Refused by device and inode after the walk, which covers firmlinks, case, `ſ`/`K` folding and normalization. Tested with `/System/Volumes/Data/...`, upper case and `/ſystem`. |
| A huge or malformed message | Only the signed app gets as far as decoding. Decoding checks every length against the bytes left before allocating, caps the body, the path count and the path length, and rejects trailing bytes; tested with truncations and a four billion count. |
| A delete of a mount point | The mount point and every ancestor of a mount point are refused up front; a volume mounted later is caught by the device and mount status check of each folder in the walk. Tested with an `hdiutil` image. |
| The helper staying alive | It exits 10 seconds after its last request, shown with `launchctl print`. A delete in progress keeps it alive until it ends. |
| The app being debugged or injected | Both binaries use the hardened runtime with no entitlements: no `get-task-allow`, no `disable-library-validation`, no `allow-dyld-environment-variables`. A process that attaches anyway invalidates the code signature, which the per-message check sees. |
| The helper not answering | **Changed**: the client first sent with `xpc_connection_send_message_with_reply_sync`, which waited for good when launchd couldn't start the helper. It now waits 30 seconds for a directory and 15 minutes for one delete, and after a failure the scanner stops asking until the status is read again. |
| An older signed Compactor with a bug | Not prevented at first. **Changed** after the security review: the helper refuses an app below `MIN_CLIENT_VERSION`, see below. |

## Not verified

- Anything as root: registering, the approval prompt, the helper reading a root-owned folder and deleting a root-owned file, unregistering and `launchctl print system/com.coderscantina.compactor.helper` afterwards, the idle exit of the root job. They wait for Mike's password.
- `SpawnConstraint` in the system domain. It was enforced for the per-user job; Apple documents it for SMAppService daemons.
- The offer for blocked folders: it needs Full Disk Access granted to the bundle, which it doesn't have here. The basket path of the offer was shown.
- The app binary's size change. The helper is 655 KB. The app adds the helper library and no new crates; its size was not compared against `0446961`.
- The separate threat review the milestone asks for. Done later, see [Security review and fixes](#security-review-and-fixes).

## Security review and fixes

A separate agent reviewed the helper read-only on 2026-11-25. Its findings were fixed on `milestone/v1`, one commit each, with `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-main`. Nothing was registered, nothing ran as root, every delete ran on generated trees under `mktemp -d`.

| # | Finding | Fix | Commit |
| --- | --- | --- | --- |
| 1, high | The debug control channel shipped in release builds and could drive Apply without a person; its only guard compared against `TMPDIR`, which the launching process sets. With the helper enabled that is a root delete. | The channel compiles only with the app's `control` feature, off by default. Without it `control`, `may_delete_in` and `listen` don't exist and no env var changes delete behavior. `bundle.sh` fails on a binary that contains `COMPACTOR_CONTROL`. | `995f4bc` |
| 2, high | The helper authenticated the code, not the user: any local account could use an approved helper. | The helper reads the sender's euid from each message's audit token and replies `NotAdmin` unless the user is in the group `admin` (`getgrouplist`). The app shows "The helper only works for administrators". Protocol version 2. The password prompt per Apply is proposed in [0010](../decisions/0010-authorization-prompt-for-helper-deletes.md). | `0a95092` |
| 3, medium | Refused-list gaps. | Trees: `/Library/{LaunchDaemons, LaunchAgents, PrivilegedHelperTools, Preferences, Keychains, Security, Extensions, SystemExtensions, StartupItems, Managed Preferences}`, `/private/var/{audit, at, vm, root}`. Itself: `/private/var/folders` and its first two levels, `/Users/Shared`, `/Library/Caches`, `/Library/Application Support`. `/cores` stays a tree. | `13fa806` |
| 4, medium | The app's permanent delete resolved children by path, so a writer inside the tree could swap a folder for a link mid-walk. | The helper's no-follow walk moved into its library (`walk::remove_dir`); `fs_ops::delete` opens the parent from `/` without following links and removes through it. | `56871e0` |
| 5a | The requirement accepted any team signature with the identifier. | Developer ID requirement as `codesign -d -r-` prints it, both directions. Each side also refuses a peer without the hardened runtime or with `get-task-allow`, `disable-library-validation` or `allow-dyld-environment-variables`. | `0405180` |
| 5b | Any older signed app passed. | `MIN_CLIENT_VERSION = "26.11.0"` in `trust.rs`, compared with the caller's `CFBundleVersion`. Raised whenever a client-side security fix ships. | `0405180` |
| 5c | `trust.sh` signed a generic probe and a debug helper with the production identifiers. | The `test-trust` feature swaps in `com.coderscantina.compactor.test` and `.helper.test`; the test signs only under those, and checks at the end that no signed file and no job is left. `bundle.sh` fails on a binary with the test identifiers. | `0405180` |
| 5d | An older signed helper copied into the bundle would still run. | `bundle.sh` signs the helper, writes its cdhash per architecture into the plist's `SpawnConstraint` (`cdhash` with `$in`), then signs the app. launchd enforces it for a per-user job, see the trust test. | `8850bf2` |
| 6, low | `getmntinfo` isn't thread-safe and requests run concurrently. | `getmntinfo_r_np`, the buffer owned and freed. | `f763211` |
| 7, low | A tree deeper than about 250 levels couldn't go: one descriptor per level, soft limit 256. | The helper at startup and the app's delete raise `RLIMIT_NOFILE` to 10240 or the hard limit. Tested with 400 levels under a soft limit of 256, which fails with `EMFILE` without the raise. | `082e2d0` |
| 8, low | Covered by 5a. | | `0405180` |
| A, plausible | Listed names went straight into `openat` and `unlinkat`. | `compactor_scan::plain_name` rejects empty, `.`, `..`, `/` and NUL. `read_dir_at` leaves such names out and counts them; the delete walk reports them and keeps their folder. | `6f38c81` |
| B, plausible | The app registered the helper from any location. | Registering needs the bundle's real path inside `/Applications`. Settings and the offer strip say "Move Compactor to the Applications folder to enable the helper". | `26c5585` |
| Also | `Listing::push` panicked past 4 GB of names in the root process. | It returns an error. | `5367c02` |

### How each was verified

- 1: the signed bundle has no `COMPACTOR_CONTROL` and no test identifier (both greps 0; a `--features control` release build and a `test-trust` debug helper each match 1). The reviewer's attack, run against `dist/Compactor.app/Contents/MacOS/compactor` with `COMPACTOR_CONTROL=1`, a `TMPDIR` of the attacker's choosing and a temp `COMPACTOR_PREFS_DIR`: the app ran and opened its window, no socket appeared, nothing answered, the generated victim file survived, and the process was stopped. The same script against a `--features control` build found the socket and got `ok 4294967297:tree`.
- 2: `admin::tests` compare `is_admin` with `id -Gn` for the current user and root, and refuse `nobody` and an unknown uid. Not run with a real non-admin account: the machine has none.
- 3: `paths::tests::every_refused_path_is_refused_in_every_spelling` covers each new entry as `/private/var/...`, `/var/...`, `/System/Volumes/Data/...` and other cases, by spelling and by identity; dropping the temp folders from the list makes it fail. `ordinary_paths_pass` shows contents of "itself" entries still pass.
- 4: `walk::tests::a_folder_swapped_for_a_link_between_listing_and_descent_is_not_followed` swaps `a/b` for a link to `outside` through a hook that runs right before each child is opened, no timing: the walk refuses with `ELOOP`, `outside/precious` and the moved folder survive. A folder replaced by another folder is refused with `EAGAIN`. `fs_ops` and `basket_apply` tests run the app's delete through the walk.
- 5: `trust.sh` below, plus `trust::tests` for the requirement text, its compilation, the version comparison and that this release passes its own floor. The new requirement strings were checked with `codesign --verify -R` against the signed bundle and helper.
- 6, 7, A, also: unit tests (`mount_points_are_listed_from_concurrent_threads`, `a_tree_deeper_than_the_default_descriptor_limit_goes`, `only_plain_names_pass`, `a_listing_past_its_offsets_fails_instead_of_panicking`; the last covers the 64 KB name, not 4 GB of names).
- B: `only_a_bundle_in_the_applications_folder_may_register`. The settings line and strip text were not looked at on screen.

### Trust test after the fixes

```
ok    linker-signed client: error unavailable
ok    ad hoc client with the app's identifier: error unavailable
ok    Developer ID client with another identifier: error unavailable
ok    client without the hardened runtime: error unavailable
ok    client with get-task-allow: error unavailable
ok    client older than the version floor: error unavailable
ok    the helper logged the refusals: yes
ok      for the hardened runtime: yes
ok      for the entitlement: yes
ok      for the version: yes
ok    signed client reads: entries 2
ok    signed client deletes a file: deleted
ok    signed client deletes a folder: deleted
ok    the tree is empty: 0
ok    a relative path: failed 22 Not an absolute path
ok    a refused path: failed 1 Refused: a protected system location
ok    helper running after a request: running
ok    idle helper not running: not running
ok    started again on demand: entries 0
ok    another build of the helper: error unavailable
ok      the kernel stopped it: OS_REASON_CODESIGNING
ok      the same build without the cdhash: entries 0
ok    helper breaking the spawn constraint: error unavailable
ok      the kernel stopped it: OS_REASON_CODESIGNING
ok    ad hoc helper refused by the client: error untrusted
ok    signed files left behind: 0
ok    launchd job left behind: 0
trust: all checks passed
```

The probes carry an Info.plist linked into `__TEXT,__info_plist`, which the signing information reads as a bundle's. "Another build" is the helper signed with one more flag (`runtime,kill`): same team and identifier, another cdhash.

### Bundle after the fixes

`scripts/bundle.sh --sign`: 22 MB. `compactor` 21,700,240 bytes, `compactor-helper` 508,800 bytes.

```
$ codesign --verify --deep --strict --verbose=2 dist/Compactor.app
dist/Compactor.app: valid on disk
dist/Compactor.app: satisfies its Designated Requirement
$ spctl -a -vv dist/Compactor.app
dist/Compactor.app: accepted
source=Developer ID
$ plutil -p .../LaunchDaemons/com.coderscantina.compactor.helper.plist   (SpawnConstraint)
"cdhash" => { "$in" => [ 0 => {length = 20, bytes = 0x7ff8873c460f659b1f30f64056f88ecdff428323} ] }
"signing-identifier" => "com.coderscantina.compactor.helper"
"team-identifier" => "3XA3ND2F7P"
$ codesign -dvvv .../compactor-helper
CDHash=7ff8873c460f659b1f30f64056f88ecdff428323
```

### What remains

- Any administrator, or a process running as one, still deletes as root without a password once the helper is approved. [0010](../decisions/0010-authorization-prompt-for-helper-deletes.md) proposes one system password prompt per Apply; it waits for Mike. Built since, see [Admin password per Apply](#admin-password-per-apply-0010).
- The cdhash constraint and the admin check are shown in the per-user launchd domain and by unit tests. In the system domain, as root, they wait for Mike's password like the rest of the root criteria.
- The `$in` form with two architectures is shown with a made-up second cdhash; a universal bundle was not built.
- The scanner's own walk still takes listed names as they come. Only `read_dir_at`, the helper's read and the delete walk reject non-plain names.

## Admin password per Apply (0010)

Recorded 2026-11-25 on branch `task/helper-auth`, based on `3325db8`, with `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-helper-auth`. Nothing was registered, nothing ran as root, no password prompt was shown, nothing was written to the authorization database. Every delete ran on generated trees in temp directories.

### What was built

- `crates/compactor-helper/src/auth.rs`: the delete right `com.coderscantina.compactor.delete`, the app's `Authorization::ask` (`AuthorizationCreate`, `AuthorizationCopyRights` with interaction allowed, extend rights and pre-authorize, `AuthorizationMakeExternalForm`, freed with destroy rights on drop), the helper's `authorized` check (`AuthorizationCreateFromExternalForm`, `AuthorizationCopyRights` with extend rights only, `AuthorizationFree` without destroying), and `register_right`, `right_exists`, `remove_right` around `AuthorizationRightSet`, `AuthorizationRightGet` and `AuthorizationRightRemove`. Raw FFI against `Security.framework`, which the helper already linked. No new crate.
- Protocol version 3: the delete request carries the 32-byte external form after its tag, and the reply `Unauthorized` is new. Still two requests.
- The helper refuses a delete with `Unauthorized` unless the right is in the database and the form holds it. As root it writes the right on the first delete of each run. `config.add.` is of the class `allow` on this Mac (`security authorizationdb read config.add.`), so any process may add a right that doesn't exist yet: the helper writes its own over it instead of trusting one that is there.
- The right's rule, not `authenticate-admin` by name: that rule is `shared` true with `timeout` 0 (`security authorizationdb read authenticate-admin`). Shared, another process of the session could reuse the credential; with a timeout of 0 the credential expires right after the app's prompt and the helper's check, which can't prompt, would fail. The helper writes the same class `user` rule for the group `admin` with `shared` false, `allow-root` false (the helper is root), `session-owner` false and no `timeout`. A right missing from the database would fall to the default rule, admin credentials shared for 300 seconds, which is why the helper refuses then.
- The basket's helper is now opened once per Apply (`basket::Helper`): `apply::run` asks before the first job when any job needs the helper, and not at all otherwise. **Order chosen**: the prompt comes first, right after the confirm, before anything is removed, so it never shows up halfway through an Apply and nothing has changed while it waits. Cancelled or denied, every helper item gets `Outcome::Unauthorized` and stays in the basket; the user's own items go as before. The result view says "No administrator's password was given, so the helper skipped N items. They stay in the basket." The review says "macOS asks for an administrator's password to remove N items." when the Apply will prompt.
- Switching the helper off unregisters it, then removes the right on a thread of its own when it exists. That shows macOS's password prompt; cancelled, the right stays, harmless.
- `probe` gained `delete-forged` and `delete-freed`. Its deletes only run with `test-trust`, so it can never show the real prompt.

### Checks

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | Pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | Pass |
| `cargo clippy -p compactor-helper --all-targets --features test-trust -- -D warnings` | Pass |
| `cargo clippy -p compactor-app --all-targets --features control -- -D warnings` | Pass |
| `cargo test --workspace` | Pass, 152 tests |
| `crates/compactor-helper/tests/trust.sh` | Pass, 31 checks, below |
| `shellcheck crates/compactor-helper/tests/trust.sh` | Pass |

New tests: `auth::tests::a_live_external_form_passes_the_check` (twice in a row, so the helper's free leaves the app's rights), `a_malformed_forged_or_freed_external_form_is_refused` (all zeros, a pattern, one byte flipped, a form whose authorization was dropped), `the_right_asks_an_admin_and_never_passes_root_or_shares` (the rule's keys); `tests::a_delete_without_a_valid_authorization_removes_nothing` in the helper binary; `protocol` round trips the authorization, rejects every truncation of it and a delete in the version 2 shape without one; `apply::tests::the_helper_is_opened_once_per_apply_and_only_for_its_items` and `a_cancelled_prompt_keeps_the_helper_items_and_removes_the_rest`. The auth tests use `system.burn`, a class `allow` right every Mac has, so they need no password.

### Trust test

Under `test-trust` the right is `system.burn`, so the probe gets a real authorization without a prompt and the helper checks a real external form over XPC. The new lines:

```
ok    a forged authorization: error unauthorized
ok    a freed authorization: error unauthorized
ok      the file stays: yes
ok      a live authorization deletes it: deleted
```

The other 27 checks are unchanged and pass, among them the deletes of a file and a folder, now with an authorization.

### Not verified

- The prompt itself, its text, Touch ID, and cancel and wrong password in the real app: they need a person and an admin password, and a test must not show the prompt on this Mac.
- `AuthorizationRightSet` as root, the right as `security authorizationdb read com.coderscantina.compactor.delete` would show it, and the helper's check of the real right with a credential from a real prompt. That the credential carries over without a second prompt rests on the rule having no timeout; shown only with the `allow` test right.
- `AuthorizationRightRemove` on switching off: it asks for a password.
- The result and review lines on screen: no screenshot was taken.

## Steps for Mike

Run these on your machine when you want to enable and check the helper. Steps 2 and 3 ask for your admin password.

1. `CARGO_TARGET_DIR=$HOME/.cache/compactor-target scripts/bundle.sh --sign`, then copy `dist/Compactor.app` to `/Applications` and open it from there.
2. Make a root-owned test tree: `sudo mkdir -p /Library/CompactorTest/inner && sudo mkfile -n 64m /Library/CompactorTest/inner/big.bin && sudo chmod 700 /Library/CompactorTest`.
3. Scan `/Library`: `CompactorTest` shows a lock. Open settings (Cmd+,), "Root helper", and switch it on. macOS shows the login items; approve "Compactor" there with your password. Settings then reads "Reads and removes what belongs to the system or others."
4. Back in the scan window, select `CompactorTest` and rescan it (R): it now shows 64 MB instead of a lock.
5. Mark `inner/big.bin`, review: it shows "Delete for good" and the line about the password. Apply: macOS asks for your password once, reading "Compactor wants to delete items that belong to the system or other users." Cancel it first: the result says the helper skipped the item and it stays. Apply again and enter the password. Check that `sudo ls /Library/CompactorTest/inner` is empty, then `sudo rm -r /Library/CompactorTest`. `security authorizationdb read com.coderscantina.compactor.delete` shows the rule: class `user`, group `admin`, `shared` and `allow-root` false, no `timeout`.
6. Wait 15 seconds: `sudo launchctl print system/com.coderscantina.compactor.helper | grep state` says `not running`.
7. Switch the helper off in settings. macOS asks for your password to remove the right. `sudo launchctl print system/com.coderscantina.compactor.helper` then says it can't find the service, and `security authorizationdb read com.coderscantina.compactor.delete` fails.
