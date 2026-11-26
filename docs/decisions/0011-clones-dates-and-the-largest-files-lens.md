# 0011: clones count once, entries carry their date, a largest files lens

Status: Adopted by Mike on 2026-11-26. Replaces the clone and date parts of [0002](0002-sizes-are-space-on-disk.md) and moves "large or old file reports" out of the briefing's out-of-scope list.

## Problem

0002 counted APFS clones at full size at every path, because finding shared blocks seemed to need a call per file. Mole, a GPL-3.0 macOS cleaner, reads a clone id and a "shares all blocks" flag per file. A test on macOS 27.2 showed `getattrlistbulk` returns both in the same directory read. pnpm installs packages as clones, so a developer's project folder can show several times the space a delete frees.

The scan also stored no dates, so nothing could say which folders are stale or which big files are old.

## Constraints

- The number must tell the user what a delete frees (0002).
- Memory per entry and scan time are the product's first requirements.
- The root helper's protocol stays as it is.

## Choice

- A file whose blocks are all shared with another file (`EF_SHARES_ALL_BLOCKS`) is grouped by its clone id and counted once per scan, at the first path reached, like hard links. Its other paths show zero with a "cloned" note. Partly shared clones still count in full: the read can't say how much they share.
- Every entry stores its modification time as 32-bit seconds. A directory carries the newest time of anything below it. The node stays 48 bytes, and 40 since the follow-up in the [evidence](../evidence/m10-insight-and-rules.md#follow-up-a-40-byte-node-names-stored-once-a-kept-list-of-largest-files).
- A largest files lens (Cmd+Shift+L) lists the 1,000 largest files outside reclaimable matches, with their age and a filter for older than 30 days, 90 days or a year. Its items go to the Trash like any mark.
- The reclaimable lens shows when each folder last changed, and the basket preview flags items changed in the last 7 days and files that share blocks with files outside the basket.
- The Apply result shows the volume's free space as measured before and after.

## Rejected alternatives

- **Keep 0002**: the numbers stay wrong for pnpm projects and Finder duplicates.
- **A "cloned" note only, sizes unchanged**: tells the user the sum is wrong without fixing it.
- **The clone id alone, without the flag**: cheaper to read, but a clone's original reports its own inode as its id, so it can't be told from a plain file and a `cp -c` copy would still count twice.
- **Reading dates only for the rows a lens shows**: no memory, but the folders' newest change needs every date below them.

## Consequences

- On `~/Development` (1.68 million entries, mostly pnpm projects) the scan takes about 10% longer: 7.6 s against 6.9 s. The flag makes APFS look at a cloned file's extents. The clone id and the date cost nothing measurable. A tree without clones scans as fast as before.
- Clone groups cost memory: 79.0 bytes per entry on that folder against 66.6 before, 52.3 unchanged on the capacity fixture. Still under the 100 MB per million entries of the briefing.
- After a delete, a twin of a removed clone takes over its size, as hard links do.
- Directories listed by the root helper carry no dates and their clones count at every path: its protocol has no such fields.

## Affected contracts

[Scan model](../contracts/scan-model.md).
