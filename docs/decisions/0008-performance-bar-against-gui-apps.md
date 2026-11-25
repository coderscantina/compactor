# 0008: the performance bar is the other GUI disk tools

Status: Adopted by Mike on 2026-11-25. The figures under "Proposed figures" are Proposed.

## Problem

"Best in class performance" and "smallest footprint" need a bar that a release can be checked against.

## Constraints

- Numbers come from measurements on the reference machine, not from memory.
- OmniDiskSweeper is installed on the reference machine. DaisyDisk and GrandPerspective are not, and DaisyDisk is paid software.

## Choice

A full scan in Compactor is faster than OmniDiskSweeper, DaisyDisk and GrandPerspective on the same folder, on the reference machine named in the [briefing](../technical-briefing.md#targets).

## Proposed figures

Mike agreed on 2026-11-25 to confirm these after milestone 02 has measured:

- First rows on screen within 100 ms of starting a scan.
- At most 100 MB resident memory per million entries.
- Navigation and scrolling at the display's refresh rate while a scan runs.
- A release binary size budget, set once the first bundle exists.

## Rejected alternatives

- **Scan time at or below dua-cli, with a fixed memory budget**: the agent's recommendation. Mike chose the GUI apps as the bar.
- **No published targets**.

## Consequences

- The comparison needs the three apps on the reference machine. Mike agreed on 2026-11-25 to install GrandPerspective and a DaisyDisk trial on the reference machine.
- GUI apps have no scan timer, so their times come from a screen recording of a scan of the same folder.
- A benchmark on a generated tree lives in the repo, so a regression shows up before a release.

## Affected contracts

None. The [technical briefing](../technical-briefing.md#targets) owns the targets.
