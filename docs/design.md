# Design

This document owns the visual rules and the key map. Mike's `app-design` skill supplies the defaults this file doesn't mention. Where this file decides, it wins.

## Defaults

- **Tone**: a quiet instrument. Neutral grays and one vivid accent. Size is shown by bar length and ink strength. There is no color per unit, and no heat scale.
- **Theme**: follows the system. Designed and reviewed in dark first, then light is drawn and checked for real. Tokens are named by role (frame, canvas, raised, text, muted, accent, danger).
- **Accent**: used for the size bars, basket marks and the Apply button, nothing else. Default is a saturated orange. Presets: orange, amber, emerald, cyan. Each preset carries its own label color chosen for contrast.
- **Type**: Geist, 15 px base, tabular figures for every size and count. Sizes align right. No monospace labels.
- **Rows**: name on the left, size on the right, smaller and quieter than the name, a rule along the row's bottom edge showing the share of the parent. Rows under 1% of the parent show no rule. The selected row is the strongest text on a gray tint.
- **Quiet states**: a reclaimable tag, a lock on a blocked folder and the "linked" note are muted text with a small icon. Only a marked row and the basket use the accent.
- **Icons**: Hugeicons free set, stroke rounded at 1.5 px, as in Shot Studio, for the interface and the quiet states. Files and folders in lists show the Material Icon Theme's icons in their own colors.
- **Update notice**: one 28 px line with 16 px side padding in 13 px muted text, "Compactor 26.12.3 is available" and a "Download" link in body ink, underlined, strong ink on hover, 8 px apart. It sits between the list and the keys strip in the picker and at the bottom of the settings window, never in a scan window, and shows only while a newer release is known and the check is on. No accent, no icon, no dismiss.
- **Components**: standard widgets from `gpui-component` ([0009](decisions/0009-gpui-component-for-standard-widgets.md)), restyled with these tokens. The columns, bars and basket list are custom gpui elements on virtualised lists.
- **Motion**: none while scanning beyond numbers and bars updating in place. Rows don't jump: during a scan a column re-sorts at most twice a second, and never moves the selected row out from under the cursor.
- **Windows**: a scan window opens at 1100x700 with a minimum of 720x420. Columns scroll horizontally and the newest column is kept in view. The picker is a small fixed-width window.
- **Screenshots**: evidence is captured at 1100x700 and at the 720x420 minimum, in dark and light.

## Window layout

- **Picker**: volumes with a used and free bar and "782 of 994 GB", then the home folder, then recent folders with when they were scanned.
- **Scan window**, top to bottom: a one-line title bar (breadcrumb to the selection, the total and the scan's progress), the columns with the basket panel on the right, and one strip under them (item count and modified date of the selection, the keys that change what happens to it).
- **About window**: 400x420 with the update notice and 400x378 without it (the window resizes when the notice comes or goes), a transparent title bar with the traffic lights, all content centered on the canvas. The app icon from `packaging/macos/AppIcon.svg` at 112 px, then "Compactor" in 22 px semibold strong ink, "Version 26.11.26" in 13 px muted (a same-day `-N` shows as `.N`; a click copies "Compactor 26.11.26" and the line reads "Copied" for 1.5 s), then the one-line description in 13 px body ink. The update notice sits below it when a release is known, as in the picker. At the bottom a row of 13 px muted text links 16 px apart (GitHub, Release notes, Report an issue, Licenses), strong ink on hover, and the footer "MIT license · © 2026 Coder's Cantina" in 12 px muted. Licenses opens the bundle's `Contents/Resources/Licenses` in Finder, and the LICENSE page on GitHub outside a bundle. No accent, no buttons, no "up to date" claim. Esc and Cmd+W close it, and a second open focuses the first.
- **Settings window**: 540x436, fixed, a 52 px title bar and a list of rows on the canvas, each at least 44 px, label in 150 px on the left and its control on the right. Every row, the root helper's two lines included, shows without scrolling, with or without the 28 px update notice at the bottom.
- **Basket panel**: always visible on the right edge, the same width empty or filled. Empty, it says how to mark and what the scan's reclaimable folders hold. Filled, it lists the marked items by size, marks the ones deleted for good, and ends with the Review button. Review opens the preview, see [0004](decisions/0004-staging-basket-with-preview-and-apply.md).

## Facts from the build

Milestone 03 settled these inside the defaults above. The tokens live in `crates/compactor-app/src/theme.rs`, which wins over the values copied here.

- **Measures**: rows 28 px everywhere in the scan window (columns, lens, palette, find, rules view, basket list, keys card), columns 252 px by default, the basket panel 216 px, so two columns and the basket fill the 720 px minimum exactly. Title bar 40 px in the transparent title bar, the window buttons centred in it. One strip of 32 px under the columns. At 1100x700 a column shows 22 full rows.
- **Type sizes**: 15 px for names and values, 13 px for row sizes and secondary lines (progress, labels after figures, notes, the strip). A row's size is regular weight in the figure ink, between body text and muted, and closer to muted than to the name (`#9aa2ae` dark, `#4f5762` light), the selected row's one step stronger in body ink; it sits on the name's baseline, moved down 0.7 px because gpui centres each line box. The same holds in every list with sizes: columns, lens, find and the basket panel. Totals that lead a panel or the title bar stay in medium weight. Sizes are decimal as in Finder (1 KB is 1,000 bytes) with one decimal, TB above 1,000 GB, whole bytes under 1 KB.
- **Surfaces**: frame (title bar, strips, the bottom strip) is darkest in dark mode, the columns and the basket sit on the canvas one step lighter, hairlines between columns and around the panel. Light mode reverses the steps so the canvas is lighter than the frame.
- **Accent presets**: each has a bar color per appearance and one fill with its label color. Orange bars `#ff7a1a` dark and `#dc4d06` light, fill `#c2410c` with a white label. Light bars are darker so each holds 3:1 on the canvas and on the selection gray. Amber, emerald and cyan fills take a near-black label. A test checks AA for text on every surface, 3:1 for the bars, and AA for each fill's label.
- **Row**: one line. An 8 px mark gutter, a 16 px icon slot (the file's or folder's Material icon, or the state's 14 px muted icon for no access, linked, other volume and rescanning, which wins over the type; nothing for "Not accounted for"), the name, its quiet notes and the rule's tag, then the size right-aligned in a fixed 76 px cell in 13 px tabular figures. The share of the parent is a 2 px rule in the accent's bar color along the row's bottom edge, from the icon slot to the size's end. No chevron, no bar under the name. In the root column of a volume the share is of the volume's used space, so the rows and "Not accounted for" add up.
- **Quiet states**: "No access" with a lock, "Linked" with a link icon and a zero size, "Other volume" with a drive icon, "Rescanning" with a refresh icon while a rescan of the row runs. The icon sits in the row's icon slot, the word after the name. Blocked and other-volume rows show a faint dash for the size. In a tight row a note shrinks before the name gives way. "Not accounted for" is a muted row with a faint rule.
- **Selection**: the column after the focused one previews the selected folder, as in Finder. The focused column's selection is the strongest text on the selection gray, other columns keep theirs on a quieter gray. Until the user moves, the selection follows the largest root entry while the scan runs. After a rescan the selection finds its way back by name.
- **Sideways scroll**: the newest column ends at the right edge, never past the focused column's left edge. It is set when the columns, the focus, the window width or a column's width change, the last only once a resize ends.
- **Title bar**: one 40 px line. A breadcrumb from the scan root to the selection beside the window buttons (2026-11-26: the root of a volume reads as the volume's name, such as "Macintosh HD", as in the picker and the window title, never as "/", which the separator already draws; any other root reads as its folder's name), the last segment strongest in medium weight, the others muted and clickable (a click selects that folder in its column and closes the lens). A path that doesn't fit keeps the root and as many segments from the end as fit, with "…" between. The breadcrumb's tooltip is the selection's absolute path, which Cmd+C copies. At the right end in 13 px: "Scanning, 84,110 items" or "Rescanning" while one runs, "5 blocked" with a lock only when folders are blocked, then the total with "logical" only in logical mode, or used and free for a volume. These items are 12 px apart, a figure and its label and the lock and its count 4 px; every item is one line of 13 px text centred in the bar, so they share one baseline and the lock sits on the text's centre line. Baseline alignment in gpui aligns a box's first child's bottom edge instead, which put "5 blocked" 3 px under the total. The right end is measured first and the breadcrumb gets the rest, so it never moves when the breadcrumb changes length.
- **Bottom strip**: one 32 px strip under the columns. The left shows what no row and no title bar shows, as one quiet sentence: "409 items, modified 22 Nov 2026 at 16:42" for the selection (of the lens's row while the lens is open), or what "Not accounted for" holds. No path and no size: the breadcrumb and the row carry those. The right shows at most the keys that change what happens to the selection, from the key map: Space Mark or Unmark while the columns have focus and the row can be marked, the basket's Space Unmark and B Columns while the basket has focus, then "? Keys" while either has focus, and "⌘K Commands" last. No navigation keys.
- **Basket panel**: a fixed 216 px panel in both states. Empty: "Space marks a row" and, only when the scan found reclaimable folders, "⌘L 188.0 MB reclaimable" in the window's size mode, which opens the lens on a click. The total follows the scan while it runs. Filled: one 28 px row per item by size, with the icon, the name, its folder (which gives way first, the full path in the tooltip), "Delete" in danger ink only on items that go for good, and the size. The total sits in the panel's header from two items up. The Review button with ⌘↩ ends the panel.
- **Column widths**: each column position (first, second, ...) keeps its own width while the window lives, through navigation, rescans and re-sorts. A handle 8 px wide is centred on each column's right hairline, also on the one against the basket, and lies over the rows and the basket's edge, so it wins over row hover and clicks. Hovered or dragged, the hairline draws 2 px in muted ink, and the pointer is the column-resize cursor. Dragging resizes that column live between 160 and 640 px, the others keep their widths, names truncate and the size cell stays fixed. While a drag lasts the strip keeps its width, so nothing scrolls under the pointer. A double-click fits the column to its longest name plus the rest of the row, within the same limits. Widen column and Narrow column move the focused column's edge by 24 px. The last width set for a position is saved in the preferences as `column_widths` and new windows open with it. Reset column widths in the palette brings every position back to 252 px, here and for new windows.
- **Keys card**: `?` opens a card with every key of the key map in two columns, read from the one key map table: the first key of each action as glyphs right-aligned in a 56 px column, the label beside it, each action once. 720 px wide or the window less 16 px a side, its top 8 px under the title bar, on the float surface with a hairline and a large shadow, scrolling when the window is short. `?`, Esc or a click anywhere closes it.
- **Scrolling** (2026-11-26): a trackpad gesture moves either the columns strip sideways or a column up and down, never both. The strip and every column lock a gesture to its dominant axis from its first events (gpui's `restrict_scroll_to_axis`), so a mostly vertical swipe with a little sideways drift leaves the strip where it is, and a sideways swipe doesn't scroll a column. A plain mouse wheel scrolls the column only.
- **Overlay card** (palette, find, go to path): one card at a time, floating over the whole window, 560 px wide or the window less 16 px a side, its top 8 px under the title bar. A 44 px field row on top, the tool's list or message under it in 28 px rows, the list as tall as the window allows down to 108 px. Find's rows are one line: the icon, the name, its folder (which gives way first) and the size. The card uses the float surface with a hairline border and a large shadow. It sits outside the columns' key context, so letters type into its field. Up and Down in the field move in the list, Enter runs the selection, Tab completes in go to path. The text field owns Cmd+C and Cmd+Enter, so in a field they only copy text and submit the field. Esc or a click outside closes the card and gives the keyboard back to what had it, unless the card moved the selection, then the columns get it.
- **Column filter**: a bar one row high at the bottom of the filtered column, on the raised surface, with the `/` key and a 24 px bordered field. Sizes and bars stay shares of the whole folder.
- **Text field**: one own single-line field (`text_field.rs`) serves the picker, settings, the overlay card and the filter. 15 px text on a 20 px line, 10 px of padding, the I-beam cursor and a 1.5 px caret in the text ink that doesn't blink. Selection is the accent at 30 percent. The placeholder is muted. A bordered field (picker, settings, filter) is 30 px high with the 6 px radius, white at 3.5 percent in dark and the canvas in light as fill, a #2f2f2f or #e5e5e5 border, and while it has focus an accent border with a 3 px accent ring at 45 percent. The overlay card's field has no box. Keys: arrows, Alt for words, Cmd or Home and End for the ends, Shift extends, Cmd+A, Cmd+C, X, V, Cmd+Z and Cmd+Shift+Z, Backspace and Delete with Alt and Cmd, double click for a word, triple click for all. Up and Down go to the start and the end unless a card captures them, Tab does nothing unless a card or window binds it, Enter and Cmd+Enter submit, Esc is the window's. Input methods compose through gpui's input handler, with the composed text underlined. Pasted line breaks and tabs become spaces.
- **Lens**: covers the columns, the basket stays beside it. On top a 40 px line with "Reclaimable", the folder count ("so far" while scanning) and the total with "on disk" or "logical", then a 28 px line of its keys (↵ Show in columns, Space Mark, ⌘A Mark all, esc Close), whole keys dropping at the end. Rows are one 28 px line like a column row: the mark gutter, the rule's label in a 148 px muted column, the folder's icon, the name, the parent path with `~` cut at its start, the size, and the share of the lens total as a 2 px rule along the bottom edge. In a tight row the path gives way first, then the name. Lens tags have no icon, the icon set has no fitting glyph.
- **Basket preview keys**: the preview and the notices take the keyboard while open and win over every Esc of the window. See the second key map table.

## Key map

One map, shown in the command palette, the keys card and, for the keys that act on the selection, the bottom strip. Arrows and hjkl are equal everywhere.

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
| Cmd+Shift+Right | Widen the focused column by 24 px |
| Cmd+Shift+Left | Narrow the focused column by 24 px |
| ? | Keys card: every key of this map |
| Esc | Close the topmost thing: keys card, palette or dialog, then lens, then filter (the lens hides the filtered columns) |

Mike adopted the whole map on 2026-11-25. The column keys and `?` were added with the scan window's redesign on 2026-11-25. Single letters and `?` act only while a column or the basket has focus, never in a text field. On a US layout macOS reports Shift+/ to gpui as the key `?` without Shift, so `?` is the binding. The lens covers the columns, so while it is open Esc closes it before a filter of the column under it.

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
- **Detail** (2026-11-25): a one-line path bar plus the key footer. Rejected: an inspector panel on the right, and no detail at all. Replaced the same day by the one bottom strip below.
- **Basket** (2026-11-25): an always visible side panel. Rejected: a footer total that opens a sheet, and the basket as a last column. The agent noted that the panel costs about one column of width. Check it at the 720x420 minimum in the first mockup.
- **Sorting** (2026-11-25): size only. Rejected: sort modes for name, count and date, and an "old" tag by age.
- **Scan window rows** (2026-11-25): variant C, scored 9. One 28 px line with the icon slot, the size in a fixed cell and the share as a 2 px rule on the bottom edge. Rejected: A (6), the share as a fill behind the row, and B (5), a fixed meter between name and size with a slash after folder names.
- **Scan window header** (2026-11-25): variant B, scored 8. One 40 px line with the breadcrumb to the selection and the total and progress small at the right end. Rejected: A (6), the target's name and total only, and C (6), name, total and item count.
- **Below the columns** (2026-11-25): one strip. The key side from A, scored 9: only the keys that change what happens to the selection, then the palette. The left side from B, scored 8: item count and modified date as one sentence, no path. Rejected: C (7), the path with the item count in its tooltip, and A's path on the left, which repeated the breadcrumb.
- **Empty basket** (2026-11-25): variant B, scored 9, a fixed panel with "Space marks a row" and the reclaimable total. Rejected: A (7), a single reclaimable line, and C (7), a 40 px rail that grows into an overlay when filled.
- **Filled basket** (2026-11-25): C's window, scored 9, with B's panel content: items by size with name, folder and size, "Delete" only on permanent items, the total from two items up, the Review button at the panel's bottom. The panel stays a fixed 216 px as in B's empty state, not C's overlay. Rejected: A (7) and B (5) as whole windows.
- **While a scan runs** (2026-11-25): variant B, scored 8, the progress small at the title bar's right end beside the total. Rejected: A (6) and C (5).
- **Keys card** (2026-11-25): variant C, scored 8, the whole key map in two columns on `?`. Only C had it. "? Keys" sits in the bottom strip and the palette so the card is found.
- **Size figures are quieter still** (2026-11-26): Mike found the size competing with the folder name in the release build. The figure ink went from `#b4bbc5` to `#9aa2ae` in dark and from `#414852` to `#4f5762` in light, a step above muted, so the name leads. The selected row's size keeps body ink; size, cell width and tabular figures are unchanged.
- **Size figures are quieter than names** (2026-11-25): Mike scored the rows 7, "reduce size font and make it less bright". Row sizes went from 15 px medium in the strongest ink to 13 px regular in the figure ink, on the name's baseline, in the columns, the lens, find and the basket panel.
- **File and folder icons from the Material Icon Theme** (2026-11-25): Mike scored the window with a filled basket 8, "better, use https://zed.dev/extensions/material-icon-theme". Every list of files or folders (columns, lens, find, basket, go to path completions, the picker's recent folders) shows the theme's icon at 16 px in its own colors, a deliberate exception to "one accent". Names map as in the theme: exact file name, then the longest extension, then the default file; folders by name in the theme's spellings, then the default folder; case doesn't matter. Closed folder icons only, and the theme's `_light` variants in light mode. State icons stay quiet and monochrome and win over the type. Each icon is rasterized once at 32 px through gpui's SVG renderer and shared by every row. In light mode the yellow, amber and pale green icons (`.env`, `.svg`, JSON, `package.json`, the assets folder) read weakest, under 2:1 on the canvas; the theme has no light variant for them.
