# Implementation milestones

Mark a milestone complete only after its acceptance criteria pass and an evidence report is linked here.

## Sequence and gates

| ID | Milestone | Dependencies | Owner | Status |
| --- | --- | --- | --- | --- |
| 01 | [Contracts, fixtures and workspace](01-contracts-fixtures-and-workspace.md) | None | Core | In progress: all criteria met locally, CI waits for a push ([evidence](../evidence/m01-contracts-fixtures-and-workspace.md)) |
| 02 | [Scanner](02-scanner.md) | 01 | Core | Complete, merged into `milestone/v1`. Competitor comparison stopped at Mike's request after OmniDiskSweeper was timed ([evidence](../evidence/m02-scanner.md)) |
| 03 | [Scan window](03-scan-window.md) | 01, 02 | App | Complete, waiting for Mike to rate the window, the design round was skipped ([evidence](../evidence/m03-scan-window.md)) |
| 04 | [Basket](04-basket.md) | 03 | App, Platform | Complete, merged into `milestone/v1` and checked again after integration. The Trash finding waits for Mike, see Known gaps ([evidence](../evidence/m04-basket.md), [integration](../evidence/integration-wave3.md)) |
| 05 | [Reclaimable rules](05-reclaimable-rules.md) | 02, 03 | Core, App | Complete, merged. Marking everything in the lens and applying deleted exactly the five expected folders at integration. The 3% criterion rests on the matcher's measured cost (0.17%), a wall-time run on an idle machine is still owed ([evidence](../evidence/m05-reclaimable-rules.md), [integration](../evidence/integration-wave3.md)) |
| 06 | [Picker, preferences and appearance](06-picker-preferences-and-appearance.md) | 03 | App, Platform | In progress: merged and checked at integration, a real drag and drop is untested and the text field's 6 MB binary cost waits for Mike ([evidence](../evidence/m06-picker-preferences-and-appearance.md), [integration](../evidence/integration-wave3.md)) |
| 07 | [Find, palette and actions](07-find-palette-and-actions.md) | 03 | App, Platform | Complete, merged and checked at integration. Shares the text field's binary cost with 06, which waits for Mike ([evidence](../evidence/m07-find-palette-and-actions.md), [integration](../evidence/integration-wave3.md)) |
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
- Emptying the Trash: the result view offers "Delete from the Trash", which deletes only what this Apply moved there, with no permission prompt. Emptying the whole Trash was not built: through Finder it needs the Automation prompt and an entitlement, directly it needs Full Disk Access. Waits for Mike, see the [m04 evidence](../evidence/m04-basket.md#emptying-the-trash).
- Go to path takes `/var`, `/tmp` and `/etc` paths as outside a scan of `/private/...`: the scan root is canonical and the typed path isn't. Tab completion has the same gap.
- Revealing a folder in Finder lets Finder write `.DS_Store` into it. Two such files in the shared `capacity` fixture broke `fixture_totals_match_the_manifest` until removed. Checks that reveal should use a temp copy, or the manifest test should skip `.DS_Store`.
- While a basket dialog is open, the footer still shows the window's keys, which the dialog doesn't pass on.
- "Grant Full Disk Access" from the palette was not run, it opens System Settings. It calls the same function as the strip's button.
