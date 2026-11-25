# Milestone 02 evidence: scanner

Recorded 2026-11-25 on branch `t3/implement-parallel-scanner`. Code at `0c1acf4`, benchmarks at `9fa1e70` (the commits after it add a test and a comment).

## Machine and versions

- MacBook Pro, Apple M1 Pro, 10 cores (8 performance, 2 efficiency), 32 GB, internal APFS SSD, macOS 27.0.1 (26A434).
- Rust 1.100.0 from `rust-toolchain.toml`. Release profile of the workspace.
- Load during the measurements: other agents built and ran the app on the same machine, `fseventsd` used about one core, and free memory was low (macOS compressed idle pages). Numbers are not from an idle machine.

## What was built

- Directories are read with `getattrlistbulk` relative to an open descriptor: name, type, device, file id, link count, allocated size (all forks, `st_blocks * 512`), data length (`st_size`), directory allocation and mount status. Paths of `PATH_MAX` bytes and more are opened in steps with `openat`.
- Eight walker threads share one last-in, first-out stack of directories. Each directory (or each 4,096 entries of a larger one) is inserted under one short write lock, never during I/O. The job thread sends progress at most every 16 ms, so `on_event` stays on one thread, and joins every walker before `Done`.
- Mount points are found by `ATTR_DIR_MOUNTSTATUS`, because `/System/Volumes/Data`, `/dev` and autofs mounts report the device id of their parent. A scan of `/` does not descend `/System/Volumes`. Directories are read once per device and inode in a job, a second path shows as `Linked`.
- A hard-linked file whose size changed is moved to the new size when another of its paths is read, so a subtree rescan matches a full scan.
- Volume figures come from `getattrlist` on the mount point (`ATTR_VOL_SIZE`, `ATTR_VOL_SPACEAVAIL`, `ATTR_VOL_SPACEUSED`). Purgeable is `kCFURLVolumeAvailableCapacityForImportantUsageKey` minus the available space, through CoreFoundation, with no new crate. That lookup takes about 126 ms, so the root job runs it beside the walk.
- No new dependencies.

## Benchmark

Command, from the repo root:

```sh
cargo run --release -p compactor-scan --example bench -- <path> [--runs N] [--cancel-ms N]
```

It prints wall time, time to the first progress event and to the first rows of the root, entries per second, heap bytes per entry, physical footprint and totals. It never prints file names.

### Capacity tree, warm cache

`scripts/fixtures.sh capacity`, 1,001,010 entries, in `$HOME/.cache/compactor-fixtures/capacity`, five runs in one process:

| Run | Wall time | First rows | Entries per second |
| --- | --- | --- | --- |
| 1 | 3.165 s | 0.6 ms | 316,324 |
| 2 | 2.792 s | 0.2 ms | 358,483 |
| 3 | 2.775 s | 0.8 ms | 360,736 |
| 4 | 2.700 s | 0.2 ms | 370,769 |
| 5 | 2.644 s | 3.9 ms | 378,649 |

- Totals equal the manifest: 37,658,624 bytes on disk, 26,772,500 logical.
- The first event comes with the root's rows, 0.2 to 3.9 ms after `Scan::start`.
- Cold cache: not measured. `purge` needs root ("Operation not permitted" without sudo).

### Home folder, read-only, warm cache

`$HOME`, one run, totals only: 5,869,663 entries in 34.429 s (170,485 per second), first rows after 22.4 ms, 678 blocked directories, 185,174,056,960 bytes on disk, 468,635,303,090 logical.

Worker count on the same folder (earlier builds, same walker):

| Walker threads | Wall time |
| --- | --- |
| 1 | 168.8 s |
| 4 | 74.1 s |
| 8 | 32.8 s (45.5 s in an earlier, less warm run) |
| 12 | 34.0 s |
| 16 | 32.5 s |
| 24 | 32.9 s |

Eight is the cap. On the capacity tree, with 1,000 files in each directory, more threads don't help at all: `getattrlistbulk` stays at about 450,000 entries per second whatever the thread count (1 thread 2.3 s, 8 threads 2.6 s in a raw probe), while `readdir` plus `fstatat` scales but is slower (172,000 per second with 8 threads). The kernel serializes those bulk reads. Real folders with smaller directories read 4 to 5 times faster with 8 threads than with 1.

### Cancel

`--cancel-ms 500` on the capacity tree, three runs: `Done(Cancelled)` 40.0, 9.4 and 10.4 ms after `cancel()`. The test `cancel_returns_promptly_and_leaves_no_walker_threads` checks that only the job thread is left after `Done` and none after the scan is dropped.

### Memory

| Tree | Heap per entry | Of which names | Node |
| --- | --- | --- | --- |
| Capacity, 1,001,010 entries | 52.3 bytes | 4.0 bytes | 48 bytes |
| `$HOME`, 5,869,663 entries | 70.6 bytes | 22.3 bytes | 48 bytes |

- Heap is malloc's bytes in use above the baseline, after the scan, so it counts compressed and swapped pages too. The rest above node and names is 0.3 bytes per entry: hard link groups and the event channel.
- Per million entries that is 52 to 71 MB, under the proposed 100 MB.
- The node stays 48 bytes (`node_stays_small`). After each job the entry and name buffers give back their growth room, in place, in 14 to 135 µs.
- Physical footprint read lower than the heap (58 bytes per entry on `$HOME`), because macOS compressed pages during the run. Resident size read lower still. The bench reports heap and footprint for that reason.

## Competitor comparison

Not run, at Mike's request. He stopped it on 2026-11-25 while it was under way. GrandPerspective 3.8.1 and DaisyDisk 4.34.2 had been installed with `brew install --cask grandperspective daisydisk` and stay installed.

Taken before the stop, on the capacity tree, warm cache:

| App | Scan time | Method |
| --- | --- | --- |
| OmniDiskSweeper 1.16 | 11.45 s, 10.89 s, 11.21 s | App launched and idle, folder handed over with `open -a`, time until the app's CPU time stopped growing for 3 s (200 ms polls, so ±0.2 s). The window titled with the folder and "37.7 MB" confirmed each scan. The app used 11.0 to 11.6 s of CPU, one core. |
| Compactor | 2.64 to 2.79 s | The bench, runs 2 to 5 above |
| GrandPerspective 3.8.1 | not measured | It ignored a folder handed over with `open -a`. Its folder dialog would need synthetic keystrokes on a screen in use |
| DaisyDisk 4.34.2 | not measured | Its process exited right after the folder was handed over, then the comparison was stopped |

## Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass: 9 unit, 1 cancel, 10 walk, 1 doc test, 2 ignored |
| `COMPACTOR_FIXTURES=$HOME/.cache/compactor-fixtures cargo test -p compactor-scan -- --ignored` | pass: all 8 fixture groups equal the manifest in both size modes, item and blocked counts (debug build, about 3.4 s for the million-entry tree, was 6.7 s), and `/System/Volumes` is not descended when `/` is scanned |

The checks ran with `CARGO_TARGET_DIR=$HOME/.cache/compactor-target-scan`. In the shared target directory another worktree's `compactor-scan` overwrote this one's, because Cargo hashes the workspace-relative path, and a test ran the other worktree's code. See the gotcha in `AGENTS.md`.

## Acceptance criteria

| Criterion | Evidence |
| --- | --- |
| Correctness fixtures equal the generator's totals in both size modes | `fixture_totals_match_the_manifest` |
| A hard-linked file counts once and the column adds up | `hard_links_count_once_and_columns_add_up`, `a_resized_hard_link_matches_a_full_scan_after_a_subtree_rescan`, unit tests in `tree.rs` |
| After any batch every parent equals the sum of its known children | `every_batch_leaves_the_tree_consistent` reads the tree on every progress event |
| Cancel returns promptly and leaves no running threads | `cancel_returns_promptly_and_leaves_no_walker_threads`, cancel timings above |
| A subtree rescan after changes on disk equals a full scan | `subtree_rescan_matches_a_full_scan`, `a_resized_hard_link_matches_a_full_scan_after_a_subtree_rescan` |
| The benchmark runs from one command, numbers next to competitor times | The bench above. Competitors: OmniDiskSweeper only, the rest not run at Mike's request |

Gaps milestone 01 named, now covered: a nested mount (`a_nested_mount_is_another_volume_and_scans_on_its_own` attaches an APFS disk image with `hdiutil`, no sudo, about 2.3 s), paths longer than `PATH_MAX` (`paths_longer_than_path_max_are_read_and_rescanned`, more than 2,048 bytes) and purgeable space.

## Not verified

- Cold cache timings: `purge` needs root.
- A full scan of `/`: only its first rows and a rescan of `/System` ran. "Not accounted for" on the internal disk is unmeasured.
- CI: the branch is not pushed. The `hdiutil` test has not run on a GitHub runner.
- Network volumes, HFS+ directory hard links and iCloud folders whose contents are not downloaded.
