# 0004: a staging basket with preview and apply

Status: Adopted by Mike on 2026-11-25

## Problem

Deleting is the one action in the app that can't be taken back cheaply. Moving to the Trash also frees no space until the Trash is emptied, so the app has to be clear about what was gained.

## Constraints

- Fully keyboard driven.
- Several scan windows can be open at once.

## Choice

- Space marks an item for the basket. Nothing is removed by a single key.
- The basket is an always visible panel on the right of each scan window. Each window has its own basket.
- The basket previews the change before anything happens: every item, where it goes (Trash or permanent delete), the total, and how much is free right away against after emptying the Trash.
- An Apply button commits the basket. Apply is the only way anything is removed.
- The default destination is the Trash, and the result offers to empty it. A modifier switches the basket to permanent delete, which asks for a second confirm. Items marked from the reclaimable lens default to permanent, since they can be regenerated. Items that need the root helper are always permanent.
- Closing a window with an unapplied basket shows a notice.
- Marking a folder covers everything in it. A marked item's descendants can't be marked separately.

## Rejected alternatives

- **Trash at once with undo**: OmniDiskSweeper's behavior. Fast, but the freed space is only real after emptying the Trash.
- **Permanent delete with a confirm per item**: no way back.
- **A footer total that opens the basket as a sheet**: the agent's recommendation, keeps the columns' full width. Mike chose the visible panel.
- **The basket as a last column**: shifts the layout when the first item is marked.
- **One basket for the whole app**: shared state across windows.

## Consequences

- The panel costs about one column of width. The 720x420 minimum has to be checked in the first mockup.
- After Apply the tree is updated directly, see the [scan model](../contracts/scan-model.md#after-a-delete).
- Emptying the Trash from the app needs a mechanism milestone 04 has to find and prove. If none works without an extra permission prompt, the result links to the Trash instead and that goes to Mike.

## Affected contracts

[Scan model](../contracts/scan-model.md), [helper protocol](../contracts/helper-protocol.md), [design](../design.md).
