# Status

Updated 2026-11-25. Read by agents at the start of a thread; rewrite it before handing back.

## Branches

- `main`: the kickoff doc set and the community files, pushed to `origin` (github.com/coderscantina/compactor).
- `milestone/v1`: the integration branch. Holds milestones 01 to 08 and the bundle part of 09, all merged and checked together: format, lint and 122 tests pass. Not pushed, so CI has never run. Merging into `main` and pushing need Mike's go.
- No task branches and no worktrees are left.

## Uncommitted work

None. `dist/` (ignored) holds the signed `Compactor.app` built from this branch, and `Compactor-previous.app`, the build without the helper that Mike may still have open.

## Running

- A security review of the root helper runs as a delegated agent (read-only). Its findings decide whether milestone 08 can close.
- Mike may have `dist/Compactor-previous.app` open (started by the orchestrator, PID 14602 at the time).

## Waiting on Mike

- Rate the real app: the mockup round of milestone 03 was skipped for a running bundle.
- Merge `milestone/v1` into `main` and push, yes or no.
- The helper's root criteria: registering it asks for his admin password. Steps are at the end of [the helper evidence](evidence/m08-root-helper.md). Wait for the security review first.
- Product decisions in the [milestone index](milestones/README.md#open-decisions): the gpui-component binary cost (the stripped binary is 22 MB), the target figures, the Esc order, the Trash finding, `/cores` in the helper's refused list.

## Next

1. Act on the helper security review: fix findings on `milestone/v1`, or bring design-level ones to Mike.
2. [Release gate](milestones/09-release-gate.md): notarization, the DMG check on another Mac, the Homebrew cask, the update notice, the idle-machine benchmark, `release.sh`. The competitor comparison stays off until Mike allows running the other apps.
3. Known gaps in the [milestone index](milestones/README.md#known-gaps): go to path with `/tmp` and `/var` spellings, the footer during basket dialogs, a real drag and drop on the picker, a physical keyboard and mouse pass.
