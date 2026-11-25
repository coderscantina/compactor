# Design

This document owns the visual rules and the key map. Mike's `app-design` skill supplies the defaults this file doesn't mention. Where this file decides, it wins.

## Defaults

- **Tone**: a quiet instrument. Neutral grays and one vivid accent. Size is shown by bar length and ink strength. There is no color per unit, and no heat scale.
- **Theme**: follows the system. Designed and reviewed in dark first, then light is drawn and checked for real. Tokens are named by role (frame, canvas, raised, text, muted, accent, danger).
- **Accent**: used for the size bars, basket marks and the Apply button, nothing else. Default is a saturated orange. Presets: orange, amber, emerald, cyan. Each preset carries its own label color chosen for contrast.
- **Type**: Geist, 15 px base, tabular figures for every size and count. Sizes align right. No monospace labels.
- **Rows**: name on the left, size on the right in the strongest ink, the bar behind or under the row showing the share of the parent. Rows under 1% of the parent show no bar. The selected row is the strongest text on a gray tint.
- **Quiet states**: a reclaimable tag, a lock on a blocked folder and the "linked" note are muted text with a small icon. Only a marked row and the basket use the accent.
- **Icons**: Hugeicons free set, stroke rounded at 1.5 px, as in Shot Studio.
- **Components**: standard widgets from `gpui-component` ([0009](decisions/0009-gpui-component-for-standard-widgets.md)), restyled with these tokens. The columns, bars and basket list are custom gpui elements on virtualised lists.
- **Motion**: none while scanning beyond numbers and bars updating in place. Rows don't jump: during a scan a column re-sorts at most twice a second, and never moves the selected row out from under the cursor.
- **Windows**: a scan window opens at 1100x700 with a minimum of 720x420. Columns scroll horizontally and the newest column is kept in view. The picker is a small fixed-width window.
- **Screenshots**: evidence is captured at 1100x700 and at the 720x420 minimum, in dark and light.

## Window layout

- **Picker**: volumes with a used and free bar and "782 of 994 GB", then the home folder, then recent folders with when they were scanned.
- **Scan window**, top to bottom: the header (target name, volume figures, scan progress), the columns with the basket panel on the right, a one-line path bar (path, size, item count, modified date of the selection), and a footer showing the keys that apply to the selection.
- **Basket panel**: always visible on the right edge. Empty, it shows the scan's reclaimable total and how to mark. Filled, it lists the marked items by size with where each goes (Trash or permanent), the total freed, and the Apply button. Review opens the preview, see [0004](decisions/0004-staging-basket-with-preview-and-apply.md).

## Facts from the build

Milestone 03 settled these inside the defaults above. The tokens live in `crates/compactor-app/src/theme.rs`, which wins over the values copied here.

- **Measures**: rows 36 px, columns 252 px, the basket panel 216 px, so two columns and the basket fill the 720 px minimum exactly. Header 52 px in the transparent title bar, path bar and footer 32 px each.
- **Type sizes**: 15 px for names, sizes and values, 13 px for secondary lines (progress, labels after figures, notes, footer). Sizes in medium weight. Sizes are decimal as in Finder (1 KB is 1,000 bytes) with one decimal, TB above 1,000 GB, whole bytes under 1 KB.
- **Surfaces**: frame (header, path bar, footer) is darkest in dark mode, the columns and the basket sit on the canvas one step lighter, hairlines between columns and around the panel. Light mode reverses the steps so the canvas is lighter than the frame.
- **Accent presets**: each has a bar color per appearance and one fill with its label color. Orange bars `#ff7a1a` dark and `#dc4d06` light, fill `#c2410c` with a white label. Light bars are darker so each holds 3:1 on the canvas and on the selection gray. Amber, emerald and cyan fills take a near-black label. A test checks AA for text on every surface, 3:1 for the bars, and AA for each fill's label.
- **Row**: an 8 px mark gutter, the name, quiet notes, the size right-aligned in tabular figures, a chevron for folders that open. The bar is 3 px under the name in the accent's bar color, its length the share of the parent. In the root column of a volume the share is of the volume's used space, so the rows and "Not accounted for" add up.
- **Quiet states**: "No access" with a lock, "Linked" with a link icon and a zero size, "Other volume" with a drive icon, "Rescanning" with a refresh icon while a rescan of the row runs. Blocked and other-volume rows show a faint dash for the size. In a tight row a note shrinks to its icon before the name gives way. "Not accounted for" is a muted row with a faint bar.
- **Selection**: the column after the focused one previews the selected folder, as in Finder. The focused column's selection is the strongest text on the selection gray, other columns keep theirs on a quieter gray. Until the user moves, the selection follows the largest root entry while the scan runs. After a rescan the selection finds its way back by name.
- **Sideways scroll**: the newest column ends at the right edge, never past the focused column's left edge. It is set when the columns, the focus or the window width change.
- **Header**: two lines beside the window buttons. The name on top, under it the progress ("Scanning, 84,110 items so far", "1,001,010 items in 12.5 s") and "5 folders blocked" with a lock. Figures on the right lead with the value: used, free, purgeable when known and capacity for a volume, the folder total with "on disk" or "logical" and the volume's free space for a folder. A narrow window drops figures whole from the end.
- **Path bar**: the path with its start cut off when long, then size with "on disk" or "logical", item count and "Modified" date. On "Not accounted for" it names the causes.
- **Footer**: the hints of the key map that apply to the selection and the focus, in key map order. Column keys show while the columns have focus, the basket's keys (Move, Unmark, Columns) while it has, neither in a text field or the lens. A row inside a marked folder shows no Space. Hints that don't fit drop whole from the end.
- **Basket panel**: empty, it says what the basket is and how to mark, then the scan's reclaimable total in the window's size mode with "⌘L Reclaimable lens" under it. The total follows the scan while it runs.
- **Overlay card** (palette, find, go to path): one card at a time, floating over the whole window, 560 px wide or the window less 16 px a side, its top 8 px under the header. A 44 px field row on top, the tool's list or message under it, the list as tall as the window allows down to 108 px. The card uses the float surface with a hairline border and a large shadow. It sits outside the columns' key context, so letters type into its field. Up and Down in the field move in the list, Enter runs the selection, Tab completes in go to path. The card and the filter bar stop Cmd+C and Cmd+Enter, so in a field they only copy text and submit the field. Esc or a click outside closes the card and gives the keyboard back to what had it, unless the card moved the selection, then the columns get it.
- **Column filter**: a bar one row high at the bottom of the filtered column, on the raised surface, with the `/` key and the field. Sizes and bars stay shares of the whole folder.
- **Lens**: covers the columns, the basket stays beside it. On top a 40 px line with "Reclaimable", the folder count ("so far" while scanning) and the total with "on disk" or "logical", then a 28 px line of its keys (↵ Show in columns, Space Mark, ⌘A Mark all, esc Close), whole keys dropping at the end. Rows are the column row height: the mark gutter, the rule's label in a 148 px muted column, the name, the parent path with `~` cut at its start, the size, and a share bar of the lens total under them. In a tight row the path gives way first, then the name. Lens tags have no icon, the icon set has no fitting glyph.
- **Basket preview keys**: the preview and the notices take the keyboard while open and win over every Esc of the window. See the second key map table.

## Key map

One map, shown in the command palette and the footer. Arrows and hjkl are equal everywhere.

| Key | Action |
| --- | --- |
| Up, Down, k, j | Move in the column |
| Right, l, Enter | Open the folder in the next column |
| Left, h | Back to the parent column |
| Space | Mark or unmark for the basket |
| Y, Cmd+Y | Quick Look |
| / | Filter the current column |
| Cmd+F | Fuzzy find in the whole scan |
| Cmd+Shift+G | Go to path |
| Cmd+K | Command palette |
| B | Move focus to the basket and back |
| Cmd+Enter | Review and apply the basket |
| R | Rescan the selected item or folder |
| Cmd+Shift+R | Rescan the whole window |
| Cmd+R | Reveal in Finder |
| Cmd+T | Open in terminal |
| Cmd+C | Copy path |
| Cmd+Shift+C | Copy a summary of the current column |
| Cmd+I | Toggle space on disk and logical size |
| Cmd+L | Reclaimable lens |
| Cmd+N | Show the picker |
| Cmd+O | Choose a folder to scan |
| Esc | Close the topmost thing: palette or dialog, then filter, then lens |

Mike adopted the whole map on 2026-11-25. Single letters act only while a column or the basket has focus, never in a text field. The lens covers the columns, so while it is open Esc closes it before a filter of the column under it.

Inside the basket preview:

| Key | Action |
| --- | --- |
| P | Switch the basket between the Trash and delete for good |
| Enter | Apply, which opens a second confirm when anything is deleted for good; in the result, close it |
| E | In the result: delete from the Trash what this Apply moved there, asks once more |
| T | In the result: open the Trash in Finder |
| Esc | Step back, close the preview, or stop a running Apply |

## Settled rules

Rules Mike settles, with the date and the rejected variants and why each lost. The `design-variants` skill adds to this list.

- **Main view** (2026-11-25): Miller columns with a size bar per row. Rejected: a single tree outline, a treemap as the main surface, and columns with a treemap toggle.
- **Tone** (2026-11-25): quiet instrument. Rejected: a heat scale (color would mean size and couldn't also mean marked), and a monospace terminal look with colored units.
- **Detail** (2026-11-25): a one-line path bar plus the key footer. Rejected: an inspector panel on the right, and no detail at all.
- **Basket** (2026-11-25): an always visible side panel. Rejected: a footer total that opens a sheet, and the basket as a last column. The agent noted that the panel costs about one column of width. Check it at the 720x420 minimum in the first mockup.
- **Sorting** (2026-11-25): size only. Rejected: sort modes for name, count and date, and an "old" tag by age.
