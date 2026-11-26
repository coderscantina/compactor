# Milestone 10: insight and rules

## Outcome

What Compactor learns from Mole, plus the agent's own suggestions, as agreed in the grill session with Mike on 2026-11-26. Sizes count APFS clones once. Every entry knows when it last changed. More folders are recognised as reclaimable, and users can switch built-in rules off. A second lens lists the largest files. The basket says more before and after Apply, and can keep a log.

## Dependencies and ownership

Requires 01 to 09. One milestone, one agent, in sequence. Decision: [0011](../decisions/0011-clones-dates-and-the-largest-files-lens.md). Contracts: [scan model](../contracts/scan-model.md), [rules](../contracts/rules.md). Mole is GPL-3.0: ideas and facts only, no code.

## Work

1. Scan data: read the clone id, the "shares all blocks" flag and the modification time in the bulk read. Group full clones like hard links. Store a 32-bit time per node, rolled up as the newest below a directory, keeping the node at 48 bytes.
2. Rules: the vetted built-ins from Mole's list of rebuildable artifacts, the tagged cache rule (`CACHEDIR.TAG`), `[[disable]]` in the rules file, and the rules view showing switched-off rules.
3. Lenses: the age column in the reclaimable lens, the largest files lens (Cmd+Shift+L, top 1,000 outside matches, A cycles an age filter).
4. Basket: the preview flags items changed in the last 7 days and files that share blocks with files outside the basket; the result shows the measured free space; the deletion log, off by default, with its setting and a palette action.
5. Window: the snapshot count on "Not accounted for", the simulator device names as a row note, the "cloned" note.

## Acceptance criteria

- Full clones count once: a cloned file's twin shows zero with a note, and removing the counted path moves its size to the twin.
- The node stays 48 bytes. The capacity fixture scans within 3% of its earlier time and memory.
- Every new built-in rule matches with its sibling and not without it. A valid `CACHEDIR.TAG` tags its folder, an invalid one doesn't, and a name rule wins.
- `[[disable]]` switches a built-in off; one that names no built-in rule is an error with its line.
- The files lens leaves out matches and shared paths, and its filter narrows by age.
- On a generated tree, Apply writes one log line per item when the log is on, and the result shows the free space before and after.

## Evidence and handoff

Report in [evidence/m10-insight-and-rules.md](../evidence/m10-insight-and-rules.md), screenshots in `evidence/m10/`. The release follows on 2026-11-27.
