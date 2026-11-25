# Milestone 05: reclaimable rules

## Outcome

Folders that can be regenerated carry a tag, and one key shows every one of them in a flat list by size with the total. A developer can add their own rules in a TOML file.

## Dependencies and ownership

Requires 02 for the rule engine and 03 for the views. Core owns the rules module of `crates/compactor-scan` and `docs/contracts/rules.md`, App owns the tag and the lens. Decision: [0006](../decisions/0006-reclaimable-rules-built-in-and-user.md).

## Work

1. Parse the [rules format](../contracts/rules.md) with line-numbered errors.
2. Match during the scan: names, globs, `~/` paths, the sibling check, and no matches inside a match. Measure the cost on the million-entry fixture.
3. The built-in list, written in the same format and compiled in. Each rule has a one-line reason why deleting is safe. Verify each path on a real machine and drop the ones that don't exist any more.
4. Load user rules at scan and rescan start. Show parse errors in the window and fall back to the built-in rules.
5. The tag on matched rows.
6. The lens with Cmd+L: every match by size, the total on top, the path of each, marking single items or all of them. Enter jumps to the item in the columns.
7. Items marked from the lens default to permanent delete in the basket. The basket's empty state shows the reclaimable total.
8. A palette action that shows the built-in rules and opens the user file, creating it with a commented example if it is missing.

## Acceptance criteria

- On the rule fixtures every expected folder matches and none of the decoys do (`target` without `Cargo.toml`, `vendor` without `composer.json`).
- A user rule from the contract's example matches, and a broken file shows the error with its line while the scan still runs.
- The lens total equals the sum of its rows and of the tagged rows in the columns.
- Scan time with rules is within 3% of scan time without.
- Marking everything in the lens and applying on a generated tree deletes exactly those folders.

## Evidence and handoff

Report in `evidence/m05-reclaimable-rules.md`, screenshots in `evidence/m05/`. Milestone 09 documents the rules file in the README.
