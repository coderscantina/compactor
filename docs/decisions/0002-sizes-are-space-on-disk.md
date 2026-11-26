# 0002: sizes are space on disk, with a toggle to logical

Status: Adopted by Mike on 2026-11-25. Clones are counted once since [0011](0011-clones-dates-and-the-largest-files-lens.md).

## Problem

On APFS the byte length of a file and the space it uses differ for sparse, compressed, hard-linked and cloned files. A scan also never adds up to the volume's used figure.

## Constraints

- The number must tell the user what a delete frees.
- Detecting blocks shared between clones needs a call per file, which is too slow for a scanner.

## Choice

- Space on disk is the default everywhere. One key switches a window to logical size.
- A file with several hard links counts once per scan.
- Clones count at full size at every path.
- The volume header shows used, free and purgeable. The root column of a volume scan has a row for the space the scan could not account for.
- Snapshots are not listed or deleted.

## Rejected alternatives

- **Space on disk with no toggle**: the agent's recommendation, one mode less. Mike wanted the toggle.
- **Logical size as the default**: matches Finder's Get Info and overstates what a delete frees.
- **Managing local snapshots in the app**: needs `tmutil` and admin rights.
- **Ignoring the gap**: users would ask why the total differs from Disk Utility.

## Consequences

- Every entry stores two sizes.
- A folder of cloned files shows more than deleting it frees. The "Not accounted for" detail names clones as one cause.

## Affected contracts

[Scan model](../contracts/scan-model.md).
