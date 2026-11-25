# Scan model

This contract owns what a scan produces and what its numbers mean. `compactor-scan` implements it, and every view reads sizes from it instead of computing its own.

## Entries

A scan starts at one root path and produces a tree of entries. An entry is a file, a directory, a symlink or another kind (socket, device). Each entry has a name, a kind, two sizes and, for directories, a count of the items below it.

- **Space on disk**: the allocated size the file system reports for the file. This is the default number everywhere, because it is what a delete frees.
- **Logical size**: the byte length of the file. One key switches every number in a window to it.
- A directory's sizes are the sums of everything below it, plus its own allocation.
- A symlink counts as the link itself. It is never followed.
- A package (`.app`, `.photoslibrary` and so on) is an ordinary directory. The user can step into it.

## Hard links

A file with more than one hard link is counted once per scan, at the first path the scan reaches. Its other paths show a size of zero with a "linked" note, so a column's rows always add up to its parent. Which path comes first depends on traversal order and may differ between scans.

## APFS clones, sparse and compressed files

- Clones are counted at full size at every path. Finding shared blocks costs a call per file and is left out. A folder of cloned files therefore shows more than deleting it frees.
- Sparse and compressed files are correct in space on disk and larger in logical size.

## Boundaries

- A scan stays on the volume of its root. A mount point below the root appears as a row marked as another volume, with no size, and can be scanned in its own window.
- A directory that can't be read is an entry with the state "blocked". It has no size and shows a lock. The scan result carries the count of blocked directories so the window can offer Full Disk Access or the helper.
- When the root is a volume root, the root column gets a synthetic last row, "Not accounted for": the volume's used space minus the scan's total on disk. It is shown only when it is positive and larger than 1% of used space. Its detail line names the likely causes: local snapshots, blocked folders, cloned files.

## Volume header

For a volume root the window header shows capacity, used, free and purgeable, read from the volume's resource values. For a folder root it shows the folder's total and the free space of its volume.

## Streaming

The scanner sends results in batches while it runs. A directory's totals grow as its children finish. The contract for a consumer: after any batch the tree is consistent (every parent equals the sum of its known children), and the scan ends with exactly one "finished" or "cancelled" message.

## Rescan

- Rescanning a directory replaces its subtree and updates the totals of every ancestor.
- Rescanning a file re-reads that one entry.
- Rescanning the root is a full scan in the same window.
- Hard link accounting stays correct across a subtree rescan: links seen outside the subtree keep their first path.
- A rescan of a path that no longer exists removes the entry.

## After a delete

When the app removes entries, it removes them from the tree and updates the ancestors directly. It does not rescan. If a delete fails for part of a directory, that directory is rescanned.

## Not part of the model

Modification dates are read for the selected item on demand by the app, not stored per entry. Owners, permissions bits and extended attributes are not stored.
