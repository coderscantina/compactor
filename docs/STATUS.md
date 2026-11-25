# Status

Updated 2026-11-25. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: the kickoff doc set and the community files, pushed to `origin` (github.com/coderscantina/compactor).
- `milestone/v1`: the integration branch for milestones 01 to 09. Holds milestone 01 (workspace, pins, fixtures, the `compactor-scan` interface with a simple walker) and the contract fixes it led to. Checks passed on the task branch. Not pushed. Merging into `main` needs Mike's go.
- `t3/scaffold-compactor-workspace`: milestone 01's task branch, merged into `milestone/v1`. Remove it with its worktree at closeout.
- Wave 2 task branches, each in a worktree under `~/.t3/worktrees/sweeper/`, started from `milestone/v1` at `7c81bc8`: the scanner (02), the scan window (03), the rule engine (05, scanner half), the bundle and signing script (09, part).

## Uncommitted work

None in the main checkout.

## Running

Four delegated agents (wave 2). All builds share `CARGO_TARGET_DIR=$HOME/.cache/compactor-target`. Fixtures are in `$HOME/.cache/compactor-fixtures`.

## Waiting on Mike

- gpui-component adds 12.4 MB to the release binary (22.7 MB with it, 10.3 MB without). Decision 0009 says this number goes back to him. Recommendation: keep it for the first release and revisit once the app's widget use is known.
- Target figures in the [milestone index](milestones/README.md#open-decisions), after milestone 02 reports.

## Next

1. Merge wave 2 into `milestone/v1` in this order: rule engine, scanner, scan window, bundle. Run the full checks after each.
2. Wave 3 in parallel: [basket](milestones/04-basket.md), [reclaimable tag and lens](milestones/05-reclaimable-rules.md) with rule matching wired into the scanner, [picker, preferences and appearance](milestones/06-picker-preferences-and-appearance.md), [find, palette and actions](milestones/07-find-palette-and-actions.md).
3. Wave 4: [root helper](milestones/08-root-helper.md), then the signed bundle and a keyboard walk for the [release gate](milestones/09-release-gate.md). The mockup round of milestone 03 was skipped at Mike's request for a running bundle: he rates the real app.
