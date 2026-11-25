# Development workflow

Use this document when taking work, changing a shared interface or closing a milestone. Scope lives in [the technical briefing](technical-briefing.md), acceptance criteria in [the milestone briefs](milestones/README.md).

## Begin an assignment

Read the assigned milestone, its dependencies and the decisions it links. State the files the task owns, the interface it consumes, the behavior it adds and the check that will exercise it. Read the existing code before editing.

One task is one usable behavior, small enough to review in one pass: a column that fills while the scan runs, a hard-linked file that counts once, a basket that moves three marked folders to the Trash. A milestone holds several tasks, and its gate requires their integrated behavior.

Briefs are written for an agent that knows nothing of earlier conversations.

## Roles and module ownership

Roles are responsibilities, not people. One agent can hold several.

| Module | Owned paths | Owner | Interface and test surface |
| --- | --- | --- | --- |
| Scanner and tree | `crates/compactor-scan`, `docs/contracts/scan-model.md` | Core | Start, cancel and rescan a scan. Stream batches. Query a directory's children by size. Remove entries after a delete |
| Rules | the rules module of `crates/compactor-scan`, `docs/contracts/rules.md` | Core | Parse a rules file with line-numbered errors. Match a directory. List the built-in rules |
| App | `crates/compactor-app`, `docs/design.md`, design tokens, the key map | App | gpui windows, columns, basket, palette, settings. Calls the scanner, never reads directories itself |
| Helper | `crates/compactor-helper`, `docs/contracts/helper-protocol.md` | Platform | The two requests, signature checks, the refused paths |
| System integration | the trash, Quick Look, Full Disk Access and volume modules of `crates/compactor-app` | Platform | Move to Trash, delete, volume figures, open the settings pane |
| Workspace and release | root `Cargo.toml`, `.github/`, `scripts/`, `packaging/`, `sources/`, `fixtures/` | Core | Checks, CI, the fixture generator, the benchmark, bundle, signing and notarization |

Keep modules deep with small interfaces. The app never calls `getattrlistbulk` or walks a directory. The scanner never deletes. Add an adapter seam only when a real second implementation exists: the helper's "read directory" next to the scanner's own read is the one case.

## Shared changes

- **Contracts**: their owner changes them. A task that needs a new field in the scan model or a new rule key proposes it in the contract first, with an example and a test.
- **Helper request list**: closed. A new request or a loosened check goes to Mike.
- **Workspace `Cargo.toml`**: Core integrates new dependencies and pins. Each deliberate pin gets a one-line comment. A new dependency needs a reason, because binary size is a product requirement.
- **Design tokens, shared components and the key map**: App owns them. Settled visual rules go into [design.md](design.md).
- **Built-in rules**: Core owns the list. A new rule states why deleting the folder is safe.

## Parallel work

Each implementing subagent gets its own git worktree under `.claude/worktrees/` and a task branch. All worktrees share one `CARGO_TARGET_DIR` outside the worktrees. Check free disk before starting several. Task branches merge into one integration branch. At closeout the worktrees and merged branches are removed, and no work exists only in a worktree. Merging the integration branch into `main` needs Mike's go.

## Decisions

Write a record under `docs/decisions/` for a choice that affects several modules: problem, constraints, choice, rejected alternatives, consequences, affected contracts. Only an answer Mike gave is Adopted. A recommendation waiting for him is Proposed and gets a line in the milestone index's open decisions.

Relaxing scope, targets, the privacy rules or the helper's limits is Mike's decision. For a failing gate, report the failing workload, the root cause evidence and alternatives that keep the requirement. Mark dependent work gated and carry on with independent tasks.

## Testing

- Correctness runs on small trees from the fixture generator milestone 01 adds: hard links, symlinks, sparse files, unreadable directories, a nested mount where it can be made, rule matches. Capacity and the [targets](technical-briefing.md#targets) run on a generated tree of at least one million entries.
- Test through real interfaces: a real directory tree on APFS in a temp dir, the real Trash call on generated files. Mock only what can't run in CI (the admin prompt, Full Disk Access), and say so in the report.
- Anything that deletes runs on generated trees only. See the rule in [AGENTS.md](../AGENTS.md).
- Before closing a UI milestone, look at every changed screen at 1100x700 and 720x420 in dark and light, check keyboard focus and every shortcut the milestone adds, and store screenshots in `evidence/mNN/`.
- Performance numbers come from release builds on the reference machine and state the fixture, commit, macOS version and whether the file system cache was warm.

## Completion report

Each task handoff states:

- Behavior delivered and files changed.
- Interface or contract changes.
- Checks run and their outcomes, including failed or unavailable ones.
- Evidence locations and fixture or source revisions.
- Remaining work and the next task that consumes this result.

A milestone closes only when every acceptance criterion has evidence. Set its status to complete and link the report in the index. A task with placeholders, skipped fixtures or unresolved failures stays in progress. Then update [STATUS.md](STATUS.md).
