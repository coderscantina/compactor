# Milestone 04: basket

## Outcome

The user marks items with Space, sees them collect in the panel on the right with the total, previews exactly what will happen, and applies it. Marked items go to the Trash or are deleted for good, and the columns update at once.

## Dependencies and ownership

Requires 03. App owns the basket module of `crates/compactor-app`, Platform owns its trash and delete module. Decision: [0004](../decisions/0004-staging-basket-with-preview-and-apply.md).

## Work

1. Mark and unmark with Space. A marked folder covers its contents: marking a parent absorbs marked children, and children of a marked folder can't be marked.
2. The basket panel: empty state, the list of marked items by size with path and destination, the total, focus with B, unmark from the panel.
3. The preview, opened with Cmd+Enter or the Review button: every item, Trash or permanent per item, the total, and the space free right away against after emptying the Trash. A modifier or a switch turns the whole basket to permanent delete.
4. The Apply button in the preview. Permanent delete asks for a second confirm that names the count and size.
5. Move to the Trash through the system call, and delete permanently, with progress and cancel for large baskets.
6. After Apply: remove the entries from the tree, update ancestors, keep the selection sensible, and show a result with what was freed and what failed and why. Rescan a folder whose delete partly failed.
7. Offer to empty the Trash from the result. Find a mechanism, prove it, and report what permission prompt it causes. If none is acceptable, link to the Trash and raise it with Mike.
8. A notice when a window with an unapplied basket is closed, and when the app quits with one.
9. Items the user can't remove are listed in the preview as needing the helper, and skipped until milestone 08.

## Acceptance criteria

- On a generated tree, marking three folders and applying moves them to the Trash, the columns and all ancestor sizes update without a rescan, and the result states the total.
- Permanent delete removes the files and asks twice.
- The preview's totals equal the sum of the marked items in the current size mode.
- Closing or quitting with a filled basket shows the notice, and cancelling it keeps the window and the basket.
- No path exists by which a single key removes a file.
- A failed delete (a read-only item in the fixture) is reported per item and the rest still applies.
- Mark, review, switch destination, apply and cancel all work without a pointer.

## Evidence and handoff

Report in `evidence/m04-basket.md`, screenshots in `evidence/m04/`. All delete tests run on generated trees. Milestone 05 sets the lens default to permanent, milestone 08 adds helper deletes.
