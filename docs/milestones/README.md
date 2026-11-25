# Implementation milestones

Mark a milestone complete only after its acceptance criteria pass and an evidence report is linked here.

## Sequence and gates

| ID | Milestone | Dependencies | Owner | Status |
| --- | --- | --- | --- | --- |
| 01 | [Contracts, fixtures and workspace](01-contracts-fixtures-and-workspace.md) | None | Core | In progress: all criteria met locally, CI waits for a push ([evidence](../evidence/m01-contracts-fixtures-and-workspace.md)) |
| 02 | [Scanner](02-scanner.md) | 01 | Core | Complete, merged into `milestone/v1`. The competitor comparison is dropped, see 0008 ([evidence](../evidence/m02-scanner.md)) |
| 03 | [Scan window](03-scan-window.md) | 01, 02 | App | Complete, rated by Mike on 2026-11-25 ([evidence](../evidence/m03-scan-window.md)) |
| 04 | [Basket](04-basket.md) | 03 | App, Platform | Complete, merged into `milestone/v1` and checked again after integration. The narrow Trash version is adopted ([evidence](../evidence/m04-basket.md), [integration](../evidence/integration-wave3.md)) |
| 05 | [Reclaimable rules](05-reclaimable-rules.md) | 02, 03 | Core, App | Complete, merged. Marking everything in the lens and applying deleted exactly the five expected folders at integration. The 3% criterion rests on the matcher's measured cost (0.17%), a wall-time run on an idle machine is still owed ([evidence](../evidence/m05-reclaimable-rules.md), [integration](../evidence/integration-wave3.md)) |
| 06 | [Picker, preferences and appearance](06-picker-preferences-and-appearance.md) | 03 | App, Platform | In progress: merged and checked at integration, a real drag and drop is untested ([evidence](../evidence/m06-picker-preferences-and-appearance.md), [integration](../evidence/integration-wave3.md)) |
| 07 | [Find, palette and actions](07-find-palette-and-actions.md) | 03 | App, Platform | Complete, merged and checked at integration. The text field is replaced before 1.0, see 0009 ([evidence](../evidence/m07-find-palette-and-actions.md), [integration](../evidence/integration-wave3.md)) |
| 08 | [Root helper](08-root-helper.md) | 02, 04 | Platform | In progress: built and tested as the ordinary user, the security review's findings fixed. The password prompt per Apply ([0010](../decisions/0010-authorization-prompt-for-helper-deletes.md)) is adopted and being built, the root criteria run in the release pass with Mike's password ([evidence](../evidence/m08-root-helper.md#security-review-and-fixes)) |
| 09 | [Release gate](09-release-gate.md) | 01 to 08 | Core | In progress |

The design round at the start of 03 needs only 01 and can run while 02 is built. The scanner half of 05 (rule parsing and matching) needs only 02 and can start beside 03.

Once 03 lands, 04, 05, 06 and 07 run in parallel. They all touch the scan window, so App integrates the key map, the footer and the tokens, and each task owns its own module. 08 starts when 04's delete path exists. 09 comes last.

## Open decisions

None. Settled by Mike on 2026-11-25: targets and the 20 MB per slice binary budget, the competitor comparison dropped ([0008](../decisions/0008-performance-bar-against-gui-apps.md)), an own text field ([0009](../decisions/0009-gpui-component-for-standard-widgets.md)), the built Esc order ([design](../design.md#key-map)), the narrow Trash version ([0004](../decisions/0004-staging-basket-with-preview-and-apply.md)), the password prompt per Apply ([0010](../decisions/0010-authorization-prompt-for-helper-deletes.md)) and the 1.0 release path ([0007](../decisions/0007-mit-distribution-and-update-notice.md)).

## Known gaps

Found by agents and waiting for a task. Remove a line when it's fixed.

- Go to path takes `/var`, `/tmp` and `/etc` paths as outside a scan of `/private/...`: the scan root is canonical and the typed path isn't. Tab completion has the same gap.
- Revealing a folder in Finder lets Finder write `.DS_Store` into it. Two such files in the shared `capacity` fixture broke `fixture_totals_match_the_manifest` until removed. Checks that reveal should use a temp copy, or the manifest test should skip `.DS_Store`.
- While a basket dialog is open, the bottom strip still shows the window's keys, which the dialog doesn't pass on.
- `?` was checked with a Shift+/ key event posted to the HID stream (US layout, keycode 44), which opened the keys card in the signed bundle, not with a hand on a keyboard. gpui reports Shift+/ as the key `?` without Shift, which is what the binding matches. Layouts where `?` sits elsewhere are untested.
- Column resizing was checked with real pointer events (one drag, one double-click posted through CoreGraphics) and synthetic ones, not with a hand on a trackpad. The drag layer also follows moves and the button release outside the window, which was not exercised.
- While the lens is open, `?` opens the keys card but the strip doesn't show "? Keys": the lens counts as neither columns nor basket focus for the strip.
- "Grant Full Disk Access" from the palette was not run, it opens System Settings. It calls the same function as the strip's button.
- The Material icons were only seen on 1x displays: their 32 px rasters are meant to be exact on Retina, which no screenshot here could show.
- The Material Icon Theme's names with a parent folder (`.github/workflows`, `.config/xrc`), its opened folder icons and its 49 recolored clones aren't used: those rows show the plain name's icon, the closed folder, or the icon a clone was made from.
