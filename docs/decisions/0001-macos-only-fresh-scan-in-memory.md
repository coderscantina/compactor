# 0001: macOS only, a fresh scan held in memory

Status: Adopted by Mike on 2026-11-25

## Problem

The brief asks for the smallest memory and disk footprint and the best scan speed. Platform reach and how scan data lives decide both.

## Constraints

- gpui runs on macOS, Linux and Windows, but the fastest directory read differs per system.
- A persisted index costs disk space and a format to maintain.
- Sizes must be correct at the moment the user decides to delete.

## Choice

- macOS only, with no portability seam. The scanner uses `getattrlistbulk` and other macOS calls directly.
- Every scan starts from scratch and streams results into the window. Scan data is never written to disk.
- Deletes done in the app update the tree directly. The user can rescan a subtree or the whole window by hand.
- One GUI binary. `compactor <path>` opens a window scanning that path. The scanner is its own crate.

## Rejected alternatives

- **macOS first with a portable scanner trait**: the agent's recommendation. Mike chose no seam.
- **macOS, Linux and Windows at v1**: three scan backends, trash implementations and packaging pipelines.
- **Live updates through FSEvents**: more moving parts for changes the user can pick up with a rescan.
- **A persisted index with diffs between scans**: disk footprint and a cache format.
- **Headless output or a TUI**: dua, gdu and ncdu already cover the terminal.

## Consequences

- A later port means reworking the scanner and every platform call.
- Changes made outside the app show up only after a rescan.
- Reopening a folder scans it again. Scan speed carries the experience.

## Affected contracts

[Scan model](../contracts/scan-model.md).
