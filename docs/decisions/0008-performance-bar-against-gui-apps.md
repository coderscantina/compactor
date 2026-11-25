# 0008: the performance bar is the other GUI disk tools

Status: Adopted by Mike on 2026-11-25. Figures adopted and the bar narrowed by Mike on 2026-11-25, see Amendment.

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

## Amendment, 2026-11-25

After milestone 02 measured first rows in 0.2 to 22 ms and 52 to 71 MB per million entries, Mike adopted:

- First rows on screen within 100 ms of starting a scan.
- At most 100 MB resident memory per million entries.
- Navigation and scrolling at the display's refresh rate while a scan runs.
- At most 20 MB for the stripped app binary, per architecture slice of the universal bundle. The release profile uses fat LTO and keeps unwinding, so a panic on the scan thread stays survivable.

The comparison with other apps is dropped. OmniDiskSweeper was timed in milestone 02 (about 4 times slower on the capacity tree); GrandPerspective and DaisyDisk are not run. The README publishes Compactor's own numbers only.

## Rejected alternatives

- **Scan time at or below dua-cli, with a fixed memory budget**: the agent's recommendation. Mike chose the GUI apps as the bar.
- **No published targets**.

## Consequences

- The comparison needs the three apps on the reference machine. Mike agreed on 2026-11-25 to install GrandPerspective and a DaisyDisk trial on the reference machine.
- GUI apps have no scan timer, so their times come from a screen recording of a scan of the same folder.
- A benchmark on a generated tree lives in the repo, so a regression shows up before a release.

## Affected contracts

None. The [technical briefing](../technical-briefing.md#targets) owns the targets.
