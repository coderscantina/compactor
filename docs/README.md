# Compactor development handoff

Compactor is a macOS app that scans a disk or folder, shows what takes the space in size-sorted columns, and removes what the user marks in a basket. It is built for people who are out of disk space and want the answer in seconds, with the keyboard.

## Read in this order

1. [Technical briefing](technical-briefing.md): scope, architecture, security, targets, release.
2. [Scan model](contracts/scan-model.md): what a size means, how entries are counted, rescans.
3. [Reclaimable rules](contracts/rules.md): the rule format, built-in and user rules.
4. [Helper protocol](contracts/helper-protocol.md): what the root helper may do.
5. [Design](design.md): visual defaults, the key map, settled rules.
6. [Milestone index](milestones/README.md): dependency order, parallel work, briefs.
7. [Development workflow](development-workflow.md): ownership, shared interfaces, completion evidence.
8. [Decisions](decisions/): the records behind the briefing. Read the ones your milestone links.

## Requirements that drive the design

| Constraint | Consequence |
| --- | --- |
| Smallest memory and disk footprint | Scan data lives in memory only, in a compact arena. No index on disk, no updater framework, few dependencies |
| Faster than the other GUI disk tools | macOS bulk directory reads, parallel traversal, rows on screen while the scan runs |
| Every action reachable by keyboard | One key map, a command palette that lists every action, a footer that shows the keys for the selection |
| A delete can't happen by accident | Nothing is removed by a single key. Items are marked into a basket, previewed and applied |
| Numbers the user can trust | Sizes are space on disk, hard links count once, and the space the scan can't see is shown as its own row |
| macOS only | Platform calls are used directly. No abstraction layer for other systems |

## References

Pinned in [sources/manifest.json](../sources/manifest.json): gpui (Apache-2.0, the UI framework), gpui-component (Apache-2.0, proposed for standard widgets) and Shot Studio (MIT, the template for workspace, bundle and release).

The product being replaced is OmniDiskSweeper 1.12 by The Omni Group. It is closed source. Compactor takes its column layout and nothing else: no code, names, icons or artwork.

## Evidence and status

Reports go under `evidence/` as `mNN-<slug>.md`, with screenshots in `evidence/mNN/`. A report states the source revision, command, fixture, machine, versions, result and what was not verified. Real file listings from Mike's disk, secrets and large workloads stay outside Git.
