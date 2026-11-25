# 0006: reclaimable hints from built-in and user rules

Status: Adopted by Mike on 2026-11-25

## Problem

A size list shows what is big, not what is safe to remove. Developers lose tens of gigabytes to folders any tool can rebuild.

## Constraints

- The product stays a size finder. It does not become a cleaner with duplicates and uninstallers.
- A name alone is not enough: `target` and `vendor` are common names for other things.

## Choice

- Recognised folders get a quiet tag in the columns.
- A flat lens lists every match in the scan by size with the total, ready to mark in bulk.
- Rules are compiled in, and users add their own in `~/.config/compactor/rules.toml`.
- A rule has a label, a name or glob, and an optional sibling that must exist next to the match.

## Rejected alternatives

- **Built-in rules only**: the agent's recommendation, no file format to keep stable. Mike wanted user rules.
- **Rules edited in a settings form**: a UI to build for an audience that edits config files.
- **Plain names without a sibling**: false matches.
- **Tags without the lens**: users would still walk the tree.
- **A full cleaner**: a different product.

## Consequences

- The TOML format is public and has to stay compatible.
- Rule matching runs inside the scan, so it must not slow it down measurably.
- Every built-in rule needs a reason why deleting the folder is safe.

## Affected contracts

[Reclaimable rules](../contracts/rules.md).
