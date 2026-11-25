# Status

Updated 2026-11-25, after the round 3 feedback on the scan window: quieter row sizes, Material file and folder icons, the header's blocked count on the baseline. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: the kickoff doc set and the community files, pushed to `origin` (github.com/coderscantina/compactor).
- `milestone/v1`: the integration branch. Holds milestones 01 to 08, the bundle part of 09, the fixes of the helper's security review and the scan window redesign from the rated variants with column resizing, and the round 3 feedback (quieter sizes, Material icons, header alignment). Format, lint (also with `--features control` and `--features test-trust`) and 146 tests pass; `trust.sh` last ran before the redesign, which doesn't touch the helper. Not pushed, so CI has never run. Merging into `main` and pushing need Mike's go.
- `t3/cb70c80f`, `t3/breadcrumb-scan-layout`, `t3/dense-scan-window`: the three throwaway scan window variants, superseded by the redesign on `milestone/v1`. Delete once Mike has seen the result.
- No task branches and no worktrees are left.

## Uncommitted work

None. `dist/` (ignored) holds the signed `Compactor.app` built from this branch with the round 3 changes (no control channel), and `Compactor-previous.app`, the redesign build Mike had open, moved aside while running. `.sources/vscode-material-icon-theme` (ignored) is the theme checkout `scripts/material-icons.ts` reads.

## Running

- Mike's `dist/Compactor-previous.app` (PID 15562), moved from `dist/Compactor.app` while it ran.

## Waiting on Mike

- Rate round 3 of the scan window: shots for both themes are in the variants3 scratchpad of the design round (`<item>--<before|after>--<dark|light>.png`).
- Third-party notices in the bundle: none ship today, see Known gaps.
- Rate the real app: the mockup round of milestone 03 was skipped for a running bundle.
- Merge `milestone/v1` into `main` and push, yes or no.
- The helper's root criteria: registering it asks for his admin password. Steps are at the end of [the helper evidence](evidence/m08-root-helper.md). The security review's findings are fixed.
- [0010](decisions/0010-authorization-prompt-for-helper-deletes.md): an admin password prompt for every Apply with root-owned items. Recommended before the helper ships.
- Product decisions in the [milestone index](milestones/README.md#open-decisions): the gpui-component binary cost (the stripped binary is 22 MB), the target figures, the Esc order, the Trash finding.

## Next

1. Build 0010 if Mike adopts it.
2. [Release gate](milestones/09-release-gate.md): notarization, the DMG check on another Mac, the Homebrew cask, the update notice, the idle-machine benchmark, `release.sh`. The competitor comparison stays off until Mike allows running the other apps.
3. Known gaps in the [milestone index](milestones/README.md#known-gaps): go to path with `/tmp` and `/var` spellings, the footer during basket dialogs, a real drag and drop on the picker, a physical keyboard and mouse pass.
