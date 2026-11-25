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
| The review's findings and their outcome are in the report | Self-review below. The separate agent's threat review the milestone asks for was not run: this task's brief said to start no subagents. It is still owed before the milestone closes. |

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

Both requirements: `identifier "<id>" and anchor apple generic and certificate leaf[subject.OU] = "3XA3ND2F7P"`, built from one `team!()` constant in `trust.rs`.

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
| An older signed Compactor with a bug | Not prevented: any version signed by the team passes. The protocol version only catches a mismatch with this helper. |

## Not verified

- Anything as root: registering, the approval prompt, the helper reading a root-owned folder and deleting a root-owned file, unregistering and `launchctl print system/com.coderscantina.compactor.helper` afterwards, the idle exit of the root job. They wait for Mike's password.
- `SpawnConstraint` in the system domain. It was enforced for the per-user job; Apple documents it for SMAppService daemons.
- The offer for blocked folders: it needs Full Disk Access granted to the bundle, which it doesn't have here. The basket path of the offer was shown.
- The app binary's size change. The helper is 655 KB. The app adds the helper library and no new crates; its size was not compared against `0446961`.
- The separate threat review the milestone asks for.

## Steps for Mike

Run these on your machine when you want to enable and check the helper. Steps 2 and 3 ask for your admin password.

1. `CARGO_TARGET_DIR=$HOME/.cache/compactor-target scripts/bundle.sh --sign`, then copy `dist/Compactor.app` to `/Applications` and open it from there.
2. Make a root-owned test tree: `sudo mkdir -p /Library/CompactorTest/inner && sudo mkfile -n 64m /Library/CompactorTest/inner/big.bin && sudo chmod 700 /Library/CompactorTest`.
3. Scan `/Library`: `CompactorTest` shows a lock. Open settings (Cmd+,), "Root helper", and switch it on. macOS shows the login items; approve "Compactor" there with your password. Settings then reads "Reads and removes what belongs to the system or others."
4. Back in the scan window, select `CompactorTest` and rescan it (R): it now shows 64 MB instead of a lock.
5. Mark `inner/big.bin`, review: it shows "Delete for good". Apply. Check that `sudo ls /Library/CompactorTest/inner` is empty, then `sudo rm -r /Library/CompactorTest`.
6. Wait 15 seconds: `sudo launchctl print system/com.coderscantina.compactor.helper | grep state` says `not running`.
7. Switch the helper off in settings. `sudo launchctl print system/com.coderscantina.compactor.helper` then says it can't find the service.
