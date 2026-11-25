# 0005: size-sorted columns, a separate picker, one window per scan

Status: Adopted by Mike on 2026-11-25

## Problem

The main view, the start screen and how scans relate to windows shape every screen of the app.

## Constraints

- Keyboard first: arrows and hjkl have to map onto the view directly.
- OmniDiskSweeper users know columns and a drive list.

## Choice

- The main view is Miller columns sorted by size, largest first, with a proportional bar per row. Size is the only sort order.
- A separate picker window lists mounted volumes with used and free bars, the home folder and recent folders. A typed path or a dropped folder works too.
- Each scan opens its own window. Several scans can run at once.
- The selected item's detail is a one-line path bar above a footer with the keys that apply.
- The keyboard model is Finder keys plus vim keys plus a command palette. The [design document](../design.md#key-map) owns the map.

## Rejected alternatives

- **A tree outline, a treemap, or columns with a treemap toggle** as the main view.
- **Volumes as the first column of one window**: the agent's recommendation. Mike chose the separate picker.
- **Scanning the home folder at launch**.
- **Sort modes for name, count and date**, and an "old" tag: both need a date per entry in memory.
- **An inspector panel**: less room for columns.
- **Finder keys only, or vim first**.

## Consequences

- Two window types, and window management for several scans.
- Entries don't store dates. The path bar reads the selected item's date on demand.
- Finding by name goes through the filter and the fuzzy find, not a sort.

## Affected contracts

[Design](../design.md), [scan model](../contracts/scan-model.md).
