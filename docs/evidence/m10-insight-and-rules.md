# Milestone 10 evidence: insight and rules

Recorded 2026-11-26 on branch `m10-insight-and-rules`, started from `604c79d` (release 26.11.26), uncommitted.

## Machine and versions

- MacBook Pro, Apple M1 Pro, 10 cores, 32 GB, internal APFS SSD, macOS 27.2.1 (26B131).
- Rust 1.100.0 from `rust-toolchain.toml`.
- Load average about 8 during the measurements.

## What was built

- **Clones and dates in the bulk read** (`attr.rs`). The attribute list adds `ATTR_CMN_MODTIME` and, with `FSOPT_ATTR_CMN_EXTENDED`, `ATTR_CMNEXT_CLONEID` and `ATTR_CMNEXT_EXT_FLAGS`. A file with `EF_SHARES_ALL_BLOCKS` carries its clone id. The single-path read's buffer grew from 256 to 1,024 bytes, room for the longest name with the new attributes.
- **Tree** (`tree.rs`). `State::Cloned`. Full clones and hard links share one accounting: a file seen at one path is kept in a small map by node index, and a group is made when a second path arrives. Its key is 12 bytes, packed, without the device. `Entry::modified()` returns the time, for a directory the newest below it. `Tree::largest_files(limit, mode)` and `Tree::shared_outside(items)`. The node stays 48 bytes: the time fills its padding.
- **Rules** (`rules.rs`, `builtin.toml`, `walk.rs`). 17 more built-in rules, the tagged cache rule found in the directory's own listing, `[[disable]]`, and `Rule::enabled` and `Rule::cache_tag`.
- **App.** The largest files lens and the age column (`reclaimable/lens.rs`), "Off" in the rules view, the "Cloned" note, the simulator note (`simulators.rs`), the preview's notes and free space (`basket/preview.rs`), the deletion log (`deletion_log.rs`, preference `deletion_log`, settings row, palette action "Show deletion log"), the snapshot count (`scan_window/detail.rs`). The settings window grew to 540x480 for the new row.

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| Full clones count once, the twin takes over on remove | Pass. `full_clones_share_an_id_and_times_match_lstat` (real `clonefile` in a temp folder), `full_clones_count_once_and_move_on_remove`, `a_removed_single_clone_leaves_the_next_path_counted`. In the app a 80 MB video and its `cp -c` copy total 80 MB, the copy shows zero with the link icon ([clones](m10/clones.png)); after the video went, the copy counted 80 MB. |
| Node 48 bytes, capacity fixture unchanged | Pass. `node_stays_small`. Capacity, five runs: 2.57, 2.61, 2.62 and 2.79 s, one outlier at 3.41 s while other work ran (2.64 s at milestone 02); heap 52.3 bytes per entry in every run (52.3 before). |
| New built-ins and the cache tag | Pass. `builtin_list_parses_and_every_rule_is_built_in`, `a_valid_cache_tag_marks_its_directory_unless_a_name_rule_matched`, the rules fixture (`fixture_matches_rules_expected`). The lens tags `.build`, `.svelte-kit`, `.pytest_cache` and a tagged `cache` ([lens](m10/lens.png)). |
| `[[disable]]` | Pass. `disable_switches_off_a_builtin_by_match_and_sibling`. The rules view shows "34 built in, 1 off, 1 yours" ([rules](m10/rules-end.png)). |
| Files lens | Pass. `largest_files_skip_matches_and_shared_paths`; filtered to older than 90 days in the app ([files](m10/files-90.png)). |
| Apply log and free space | Pass on a generated tree in `$TMPDIR` through the control channel: three log lines (trashed, deleted, deleted) with sizes on disk, "Free space now, up 13.0 MB" after deleting 13.0 MB ([preview](m10/preview.png), [result](m10/result.png)). `lines_append_and_rotate_past_the_limit`, `times_are_utc`. |

Also: `only_backup_snapshots_count` and an APFS disk image with a blocked folder, whose strip reads "No local snapshots." ([snapshots](m10/snap.png)); `a_device_plist_gives_name_and_os` and a fake simulator folder ([simulator](m10/sim.png)); the settings row ([settings](m10/settings.png)).

## Cost on a real folder

`$HOME/Development`, read-only, 1.68 million entries, mostly pnpm projects whose files are clones of the pnpm store. Three alternating runs each.

| Build | Wall time | Heap per entry |
| --- | --- | --- |
| `main` | 6.7 to 7.1 s | 66.6 bytes |
| This branch | 7.5 to 7.7 s | 79.0 bytes |

- Time: `ATTR_CMNEXT_EXT_FLAGS` alone costs the 10%: APFS looks at a cloned file's extents. Without the fork attributes the branch ran 6.7 to 6.9 s; with the clone id alone 6.9 to 7.0 s; the date costs nothing measurable. The earlier probe that found "about 0%" used files that weren't clones.
- Memory: 406,681 paths in 110,648 clone groups and 51,929 single clones. A first version cost 23.5 bytes per entry; the single-path map, the packed key and `u32` indexes brought it to 12.4.
- The clone id alone can't replace the flag: the original of a `cp -c` copy reports its own inode as its id, so it can't be told from a plain file. See [0011](../decisions/0011-clones-dates-and-the-largest-files-lens.md).

## Checks

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the `control` and `test-trust` clippy runs: clean.
- `cargo test --workspace`: all pass. `COMPACTOR_FIXTURES=$HOME/.cache/compactor-fixtures cargo test --release -p compactor-scan -- --ignored`: all pass.
- HFS+, FAT32 and ExFAT disk images read without errors with the new attributes.

## Not verified

- A non-zero snapshot count in the app: making a local snapshot needs admin rights. The parser is tested on sample output.
- "Delete from the Trash" in the result: this shell has no Full Disk Access, so the Trash can't be read ("Operation not permitted"). Not changed by this milestone.
- The root helper path: its protocol has no dates or clone ids, so folders it lists show no age and count clones at every path. Not run as root.
- Light mode screenshots.

## Found on the way

- On FAT32 through FSKit, `ATTR_FILE_ALLOCSIZE` reads 512 bytes for a 300 KB file, so space on disk is far too low there. Same on `main`.

## Follow-up: scan footprint

Commit `1415168`, by a delegated agent, keeps one indexed group per inode or clone id and tracks each group's paths in fields that file nodes leave unused. Medians of three alternating runs: `~/Development` 79.1 to 70.7 heap bytes per entry, full scan 7.375 to 7.371 s, 5,000 rescans of one file 762 to 29 ms; capacity unchanged (52.3 bytes, 2.65 s). Totals equal `4b7bc0b` on both trees. Checked again after the merge: one run on `~/Development` gave 70.7 bytes per entry in 7.56 s.
