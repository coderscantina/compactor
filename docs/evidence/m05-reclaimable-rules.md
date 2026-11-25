# Milestone 05 evidence: reclaimable rules

Recorded 2026-11-25 on branch `t3/reclaimable-rules-lens`, started from `9b6efba` (milestones 02 and 03 merged). Code at `c506cf9`.

## Machine and versions

- MacBook Pro, Apple M1 Pro, 10 cores, 32 GB, internal APFS SSD, macOS 27.0.1 (26A434).
- Rust 1.100.0 from `rust-toolchain.toml`.
- Load during every measurement: other agents built and ran their worktrees on the same machine. The load average was between 31 and 78. Wall times swing by up to 30% between identical runs.

## What was built

- **Matching in the scan.** `ScanOptions::rules` carries an `Arc<RuleSet>`. Each walker matches the directories of a listing before inserting it, against the names in that same listing for the sibling check. `RuleSet::matches` now takes the parent directory instead of the directory's own path, so no path is built per directory: a `~/` rule compares the parent only after its name matched. A directory that is a match or inside one queues its children with a flag, and they are not matched. Rescans read the rules of their own job (`Scan::set_rules`), and a rescan inside a match stays unmatched.
- **Tree queries.** The tree keeps a side list of tagged ids, filled when an entry is inserted, filtered for removed entries on reading and compacted when a job ends. `Tree::reclaimable()` lists the live matches, `Tree::reclaimable_total()` sums their sizes, `Entry::rule_label()` names a tag, `Tree::rules()` is the rule set of the latest job. A scan of a whole home folder has about 3,200 matches, so the list costs nothing worth measuring and saves a pass over 6 million entries.
- **Memory fix.** A root rescan used to mark the old tree removed and append a new one. It now truncates the arena to the root and starts a new id generation. `EntryId` carries the generation (8 bytes instead of 4), the root keeps its id, and an old id resolves to `None`. The node stays 48 bytes.
- **Rules file.** `~/.config/compactor/rules.toml`, or `COMPACTOR_RULES_FILE`, is read at every scan and rescan. On an error the window shows a quiet strip with the message and its line ("Rules file not used, line 3: ... Scanning with the built-in rules.") with "Open rules file" and "Dismiss", and the scan uses the built-in rules.
- **Tag.** A decorator adds the rule's label as a muted note on matched rows. In a tight row it truncates before the name. It has no icon: the icon set holds no fitting glyph, and adding one touches the shared token file.
- **Lens.** Cmd+L covers the columns with every match by size: mark gutter, label, name, parent path (with `~`), size and a share bar of the lens total. On top: count, total in the window's size mode, and the keys. Arrows and j/k move, Enter (also right and l) closes the lens and selects the item with `ScanWindow::navigate_to`, Esc and Cmd+L close it. Space and Cmd+A ("Mark all") call a `LensMarker` and show as disabled until one is registered. While a scan runs the list re-sorts at most twice a second, like a column.
- **Rules view and file.** "Show built-in rules" lists label, match and sibling of every rule, with "Yours" on user rules. "Open rules file" writes the contract's example, commented out, when the file is missing, then runs `open -t` on it.

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| On the rule fixtures every expected folder matches and none of the decoys do | Pass. `fixture_matches_rules_expected` (ignored test, `COMPACTOR_FIXTURES`) compares the tagged paths and labels of a scan of `rules` with `rules.expected` exactly: 5 matches, no `decoy/target`, no `lonely/node_modules`, no nested `node_modules`. `matches_need_their_sibling_and_none_nest` covers the same on a temp tree, with a `node_modules` that has its `package.json` inside a `target`. |
| A user rule from the contract's example matches, and a broken file shows the error with its line while the scan still runs | Pass. `matches_need_their_sibling_and_none_nest` scans with the contract example: `.nuxt` is tagged "Nuxt cache". In the app, a file with `match = "a/b"` shows the strip with "line 3" and the scan finishes with the built-in tags (`error-*.png`). |
| The lens total equals the sum of its rows and of the tagged rows in the columns | Pass. The lens total is computed from its rows, and the rows are `Tree::reclaimable()`, the same entries the tag decorator marks. On the fixture the lens shows 69.6 KB over rows of 41.0, 16.4, 4.1, 4.1 and 4.1 KB (69.7 KB after rounding each), the sizes the tagged rows show in the columns. `Tree::reclaimable_total()` equals the sum of the entries' sizes in a test. |
| Scan time with rules is within 3% of scan time without | Not proven on wall time, cost measured directly instead. See below. |
| Marking everything in the lens and applying on a generated tree deletes exactly those folders | Waits for the basket of milestone 04. The lens side is done: Cmd+A calls `LensMarker::mark` for every unmarked row. |

Further checks:

- `tags_survive_rescans_and_a_rescan_inside_a_match_stays_unmatched`: rescans of `node`, `node/node_modules`, `node/node_modules/a` and `rust/target/debug`, then of the root, leave the same tags and the same total.
- `removing_a_match_takes_it_out_of_the_total` and `a_home_path_rule_matches_that_one_directory`.
- `root_rescan_reuses_the_arena_and_retires_old_ids`: two root rescans leave the arena at 6 nodes and the same name bytes, an old id returns `None`, the root keeps its id.
- In the app over the control socket: R on `rust/target` and Cmd+Shift+R keep the tags, Enter in the lens selected `node/node_modules` in the columns, Esc closed the lens and j then moved in the columns.

## Scan time with and without rules

Command: `cargo run --release -p compactor-scan --example bench -- <path> [--rules]`. `--rules` scans with the built-in rules and prints the match count and total. Warm cache, runs interleaved.

**Capacity fixture** (1,001,012 entries, 1,011 directories), 8 runs each: median 2.78 s without rules, 2.72 s with. The fixture has few directories, so it barely exercises the matcher.

**Home folder** (read-only, about 6 million entries, 352,443 directories, 3,190 matches, 52.8 GB reclaimable on disk), three interleaved pairs:

| Run | Without | With |
| --- | --- | --- |
| 1 | 39.2 s | 42.6 s |
| 2 | 50.5 s | 54.7 s |
| 3 | 47.8 s | 70.3 s |

An earlier batch of three pairs gave 71.9, 53.8, 53.8 s without and 57.1, 47.6, 76.1 s with. Identical runs differ by more than the effect, so wall time can't show 3% on this machine today.

**Matcher cost, measured inside the scan.** A temporary timer around the matching step (not committed) summed 60 ms of CPU time over the 352,443 directories of a 35.9 s home scan. Even if all of it sat on the critical path that is 0.17% of the scan, spread over eight walkers about 0.02%. The other costs of rules are a flag per queued directory and a push per match. The criterion holds by this measure. A wall-time comparison on an idle machine is still owed.

## Memory after root rescans

A scratch program (not committed) scanned the capacity fixture and rescanned the root twice, printing the heap in use after each job.

| | Scan | Root rescan 1 | Root rescan 2 |
| --- | --- | --- | --- |
| Before the fix (`9b6efba`) | 52.3 MB | 104.4 MB | 156.4 MB |
| After the fix | 52.3 MB | 52.3 MB | 52.3 MB |

On the 5.9 million entry home folder that is about 300 MB kept per root rescan.

## Screenshots

In `evidence/m05/` in the worktree, not tracked by Git (`.gitignore` keeps evidence images local): `cols`, `lens`, `error` and `rules`, each at 1100x700 and 720x420 in dark and light. Taken on the `rules` fixture with a scratch rules file through `COMPACTOR_RULES_FILE`. The rules view was opened with a temporary key binding, since the palette of milestone 07 isn't merged yet; that binding was removed before the commit.

## Not verified

- Wall-time scan cost on an idle machine, see above.
- Marking from the lens and applying: needs the basket.
- "Open rules file" was not run in the app, so `open -t` launching an editor is untested. File creation is covered by `the_created_file_parses_and_uncommented_adds_the_example`. The real `~/.config/compactor/` was never touched.
- A sibling in a later 4,096-entry chunk than its match is missed, as documented in the rules contract. No test builds such a directory.
