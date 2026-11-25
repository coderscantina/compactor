# Implementation milestones

Mark a milestone complete only after its acceptance criteria pass and an evidence report is linked here.

## Sequence and gates

| ID | Milestone | Dependencies | Owner | Status |
| --- | --- | --- | --- | --- |
| 01 | [Contracts, fixtures and workspace](01-contracts-fixtures-and-workspace.md) | None | Core | In progress: all criteria met locally, CI waits for a push ([evidence](../evidence/m01-contracts-fixtures-and-workspace.md)) |
| 02 | [Scanner](02-scanner.md) | 01 | Core | Complete, merged into `milestone/v1`. Competitor comparison stopped at Mike's request after OmniDiskSweeper was timed ([evidence](../evidence/m02-scanner.md)) |
| 03 | [Scan window](03-scan-window.md) | 01, 02 | App | Complete, waiting for Mike to rate the window, the design round was skipped ([evidence](../evidence/m03-scan-window.md)) |
| 04 | [Basket](04-basket.md) | 03 | App, Platform | Complete, the Trash finding waits for Mike ([evidence](../evidence/m04-basket.md)) |
| 05 | [Reclaimable rules](05-reclaimable-rules.md) | 02, 03 | Core, App | In progress: marking from the lens into the basket is wired at integration ([evidence](../evidence/m05-reclaimable-rules.md)) |
| 06 | [Picker, preferences and appearance](06-picker-preferences-and-appearance.md) | 03 | App, Platform | In progress: criteria met on the task branch, a real drag and drop and the binary size cost of the text field wait ([evidence](../evidence/m06-picker-preferences-and-appearance.md)) |
| 07 | [Find, palette and actions](07-find-palette-and-actions.md) | 03 | App, Platform | Planned |
| 08 | [Root helper](08-root-helper.md) | 02, 04 | Platform | In progress: built and tested as the ordinary user; the root criteria wait for Mike's password and the separate threat review is owed ([evidence](../evidence/m08-root-helper.md)) |
| 09 | [Release gate](09-release-gate.md) | 01 to 08 | Core | Planned |

The design round at the start of 03 needs only 01 and can run while 02 is built. The scanner half of 05 (rule parsing and matching) needs only 02 and can start beside 03.

Once 03 lands, 04, 05, 06 and 07 run in parallel. They all touch the scan window, so App integrates the key map, the footer and the tokens, and each task owns its own module. 08 starts when 04's delete path exists. 09 comes last.

## Open decisions

Waiting for Mike. One line each with a recommendation and a link to its record. Remove the line once the record says Adopted.

- **Target figures**: first rows within 100 ms, at most 100 MB per million entries, a binary size budget. Mike confirms them once milestone 02 has measured. [0008](../decisions/0008-performance-bar-against-gui-apps.md)

## Known gaps

Found by agents and waiting for a task. Remove a line when it's fixed.

- No website or domain is chosen. compactor.app and compactor.dev are in use.
- Emptying the Trash from the app has no proven mechanism yet. Milestone 04 investigates.
