# Milestone 02: scanner

## Outcome

`compactor-scan` scans a folder or volume in parallel, streams a consistent tree while it runs, and reports sizes as the [scan model](../contracts/scan-model.md) defines them. A benchmark shows how it compares with the other GUI tools.

## Dependencies and ownership

Requires 01. Core owns `crates/compactor-scan` and `docs/contracts/scan-model.md`. Decisions: [0001](../decisions/0001-macos-only-fresh-scan-in-memory.md), [0002](../decisions/0002-sizes-are-space-on-disk.md), [0008](../decisions/0008-performance-bar-against-gui-apps.md).

## Work

1. Read directories with `getattrlistbulk`: name, kind, both sizes, link count, file id, device.
2. Store entries in a compact arena. Measure bytes per entry and keep names out of per-entry heap allocations.
3. Traverse in parallel and send batches to a consumer. Support cancel.
4. Count hard links once, stay on the root's volume, list symlinks without following, mark blocked directories.
5. Compute the volume figures and the "Not accounted for" row.
6. Query interface for the app: children of a directory sorted by size, an entry's path, totals, and removal of entries after a delete.
7. Rescan a subtree, a single file and the root, keeping hard link accounting correct.
8. Leave a seam for reading a blocked directory through another source, which milestone 08 fills with the helper.
9. Benchmark on the generated million-entry tree: wall time cold and warm, time to first batch, peak resident memory. Record the same folder's scan time in OmniDiskSweeper from a screen recording, and in DaisyDisk and GrandPerspective once Mike has agreed to install them.

## Acceptance criteria

- On every correctness fixture the totals equal the values the generator declares, in both size modes.
- A hard-linked file counts once, and the column still adds up to its parent.
- After any batch, every parent equals the sum of its known children.
- Cancelling returns promptly and leaves no running threads.
- A subtree rescan after files are added or removed on disk yields the same tree as a full scan.
- The benchmark runs from one command and its numbers are in the report, next to the competitor times that could be taken.

## Evidence and handoff

Report in `evidence/m02-scanner.md` with machine, macOS version, commit and cache state. The numbers go to Mike for the open target figures. Milestones 03, 05 and 08 consume the query, rescan and blocked-directory interfaces.
