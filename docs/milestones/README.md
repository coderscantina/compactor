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
| 08 | [Root helper](08-root-helper.md) | 02, 04 | Platform | In progress: built and tested as the ordinary user, the security review's findings fixed. The root criteria wait for Mike's password, and the password prompt per Apply ([0010](../decisions/0010-authorization-prompt-for-helper-deletes.md)) waits for his decision ([evidence](../evidence/m08-root-helper.md#security-review-and-fixes)) |
| 09 | [Release gate](09-release-gate.md) | 01 to 08 | Core | Planned |

The design round at the start of 03 needs only 01 and can run while 02 is built. The scanner half of 05 (rule parsing and matching) needs only 02 and can start beside 03.

Once 03 lands, 04, 05, 06 and 07 run in parallel. They all touch the scan window, so App integrates the key map, the footer and the tokens, and each task owns its own module. 08 starts when 04's delete path exists. 09 comes last.

## Open decisions

Waiting for Mike. One line each with a recommendation and a link to its record. Remove the line once the record says Adopted.

- **Target figures**: milestone 02 measured first rows in 0.2 to 22 ms and 52 to 71 MB per million entries, warm and under load. Recommended: adopt 100 ms and 100 MB per million entries, and a 25 MB budget for the stripped app binary (22 MB today). [0008](../decisions/0008-performance-bar-against-gui-apps.md)
- **Component library cost**: gpui-component adds about 12 MB unstripped and its text field another 6 MB. Recommended: keep it for the first release, the stripped app binary is 22 MB. [0009](../decisions/0009-gpui-component-for-standard-widgets.md)
- **Esc order**: Esc closes an overlay, then the lens, then the filter, because the lens hides the filtered columns. The adopted key map says filter before lens. Recommended: keep the built order. [Design](../design.md#key-map)
- **Emptying the Trash**: the result view deletes only what this Apply trashed, with no permission prompt. Emptying the whole Trash needs an Automation prompt or Full Disk Access. Recommended: keep the narrow version. [0004](../decisions/0004-staging-basket-with-preview-and-apply.md)
- **An admin password for every helper delete**: the helper answers administrators only, but any admin account, or a process of one, deletes as root without a password once the helper is approved. Recommended: adopt one system password prompt per Apply that holds root-owned items, before the helper ships. [0010](../decisions/0010-authorization-prompt-for-helper-deletes.md)
- **Competitor comparison**: stopped at Mike's request after OmniDiskSweeper was timed (about 4 times slower on the capacity tree). GrandPerspective and DaisyDisk are installed and were not run. Decision 0008's bar stays unproven for those two until he allows it. [0008](../decisions/0008-performance-bar-against-gui-apps.md)

## Known gaps

Found by agents and waiting for a task. Remove a line when it's fixed.

- No website or domain is chosen. compactor.app and compactor.dev are in use.
- Emptying the Trash: the result view offers "Delete from the Trash", which deletes only what this Apply moved there, with no permission prompt. Emptying the whole Trash was not built: through Finder it needs the Automation prompt and an entitlement, directly it needs Full Disk Access. Waits for Mike, see the [m04 evidence](../evidence/m04-basket.md#emptying-the-trash).
- Go to path takes `/var`, `/tmp` and `/etc` paths as outside a scan of `/private/...`: the scan root is canonical and the typed path isn't. Tab completion has the same gap.
- Revealing a folder in Finder lets Finder write `.DS_Store` into it. Two such files in the shared `capacity` fixture broke `fixture_totals_match_the_manifest` until removed. Checks that reveal should use a temp copy, or the manifest test should skip `.DS_Store`.
- While a basket dialog is open, the bottom strip still shows the window's keys, which the dialog doesn't pass on.
- `?` was checked with a Shift+/ key event posted to the HID stream (US layout, keycode 44), which opened the keys card in the signed bundle, not with a hand on a keyboard. gpui reports Shift+/ as the key `?` without Shift, which is what the binding matches. Layouts where `?` sits elsewhere are untested.
- Column resizing was checked with real pointer events (one drag, one double-click posted through CoreGraphics) and synthetic ones, not with a hand on a trackpad. The drag layer also follows moves and the button release outside the window, which was not exercised.
- While the lens is open, `?` opens the keys card but the strip doesn't show "? Keys": the lens counts as neither columns nor basket focus for the strip.
- "Grant Full Disk Access" from the palette was not run, it opens System Settings. It calls the same function as the strip's button.
- The Material icons were only seen on 1x displays: their 32 px rasters are meant to be exact on Retina, which no screenshot here could show.
- The Material Icon Theme's names with a parent folder (`.github/workflows`, `.config/xrc`), its opened folder icons and its 49 recolored clones aren't used: those rows show the plain name's icon, the closed folder, or the icon a clone was made from.
- The app bundle carries no third-party notices. Geist, Hugeicons and the Material Icon Theme are credited by license files beside their assets in the source tree only; MIT asks for the notice in copies of the software.
