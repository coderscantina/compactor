# Milestone 06: picker, preferences and appearance

## Outcome

Opening Compactor shows the drives, the home folder and recent folders. Enter starts a scan in its own window, and several can run at once. The app follows the system's light or dark mode, and the user picks an accent.

## Dependencies and ownership

Requires 03. App owns the picker and settings modules, Platform owns the volume and Full Disk Access modules. Decisions: [0005](../decisions/0005-columns-picker-and-windows.md), [0003](../decisions/0003-permissions-and-root-helper.md).

## Work

1. The picker window: mounted volumes with used and free bars and figures, the home folder, recent folders with when they were scanned. It updates when a volume mounts or unmounts.
2. Enter opens a scan window. A typed path, a dropped folder and Cmd+O work too. Cmd+N brings the picker back.
3. Several scan windows at once, each with its own scan and basket. Scanning a path that already has a window brings that window forward.
4. The preferences file from the [briefing](../technical-briefing.md#data-and-compatibility): recents, theme, accent, size mode, update check, terminal app.
5. A settings window: appearance (system, dark, light), accent presets, default size mode, terminal app, update check, clear recents.
6. The light theme, drawn and checked next to dark on every screen that exists.
7. The Full Disk Access hint: shown when a scan ends with blocked folders, with a button that opens the settings pane, and dismissed for good on request.
8. Closing the last window quits the app.

## Acceptance criteria

- With no argument the app opens the picker, and every target type starts a scan: a volume, home, a recent folder, a typed path, a dropped folder.
- Two scans run at once without slowing each other's windows.
- Preferences survive a restart. Deleting the file gives the defaults.
- Every screen passes a look in dark and light with each accent preset, and text contrast holds for each.
- The picker and the settings window can be used without a pointer.
- Mounting and unmounting a disk image updates the picker.

## Evidence and handoff

Report in `evidence/m06-picker-preferences-and-appearance.md`, screenshots in `evidence/m06/`. Milestone 08 adds the helper switch to settings, milestone 09 the update check.
