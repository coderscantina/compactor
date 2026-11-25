# Milestone 07: find, palette and actions

## Outcome

The user finds anything in a scan by name, jumps to a path, and reaches every action from a command palette that also teaches the shortcuts. The selection can be previewed, revealed in Finder, opened in a terminal or copied.

## Dependencies and ownership

Requires 03. App owns the palette, filter and find modules and the key map in [design.md](../design.md#key-map), Platform owns the Finder, terminal and Quick Look calls.

## Work

1. Every action is a gpui action with one entry in the key map. The footer and the palette read from that one list.
2. The command palette with Cmd+K: fuzzy match on action names, the shortcut beside each, actions that don't apply shown disabled.
3. The column filter with /: narrows the current column as the user types, Esc clears it.
4. Go to path with Cmd+Shift+G: a path inside the scan opens the columns down to it, with completion on names.
5. Fuzzy find with Cmd+F across the whole scan: results by match quality then size, with path and size, Enter jumps to the item. It searches the names already in memory and must not block the window on the million-entry fixture.
6. Quick Look with Y and Cmd+Y on the selected file.
7. Reveal in Finder with Cmd+R. Open in terminal with Cmd+T, using the terminal app from the preferences (Terminal.app by default), at the folder or the file's parent.
8. Copy the path with Cmd+C. Copy a text summary of the current column with Cmd+Shift+C: one line per row with size and name, and the total.
9. Check every shortcut against macOS and gpui defaults for clashes, and bring changes to the map to Mike.

## Acceptance criteria

- Every action of the app appears in the palette with its shortcut, and running it from the palette does the same as the key.
- The footer shows only keys that apply to the current selection and focus.
- Fuzzy find on the million-entry fixture shows results while typing without dropping frames.
- Go to path lands on the right row for a nested path and says so when the path is outside the scan.
- Reveal, terminal, Quick Look and both copies work on a file and on a folder.
- Single-letter keys do nothing while a text field has focus.

## Evidence and handoff

Report in `evidence/m07-find-palette-and-actions.md`, screenshots in `evidence/m07/`. Milestone 09 takes the shortcut list for the README.
