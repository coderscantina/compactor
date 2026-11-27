# 0009: gpui-component for standard widgets

Status: Adopted by Mike on 2026-11-25, amended on 2026-11-25: the text input is our own. Replaced by [0012](0012-no-gpui-component.md) on 2026-11-26

## Problem

The app needs text inputs (filter, go to path, palette), dialogs, switches and a settings page. gpui ships none of them. Mike adopted the recommendation below after the kickoff.

## Constraints

- Binary size is a product requirement.
- Shot Studio already uses `gpui-pre =0.3.11` with `gpui-component =0.9.0` and restyles it with its own tokens. On 2026-11-25 crates.io lists gpui 0.2.2 and gpui-component 0.11.0.
- gpui-component decides which gpui snapshot can be used. A second gpui in the build is incompatible.

## Choice

Use gpui-component for inputs, dialogs, switches, menus and the settings page, on the same pins as Shot Studio unless milestone 01 finds a newer pair that builds. The columns, bars and basket list stay custom elements on raw gpui.

## Amendment, 2026-11-25

gpui-component's input pulls in editor parts Compactor doesn't use (rope, LSP types, editor and textarea modes), about 2 to 3 MB of the binary by estimate, and no feature turns them off. Mike chose to replace it before 1.0 with an own single-line field on raw gpui: cursor, selection, word moves, copy, cut, paste, undo and IME input through gpui's input handler. It serves the picker, settings, go to path, find, the filter and the palette. Dialogs, switches and menus stay on gpui-component.

## Rejected alternatives

- **Raw gpui only**: the smallest binary, but a text input with selection, IME and clipboard is weeks of work that Shot Studio already avoided.
- **Copying the few widgets needed into the repo**: a fork to maintain.

## Consequences

- Milestone 01 measures what gpui-component adds to the release binary and reports it. If it is more than Mike accepts, the choice comes back to him with the number.
- Upgrades of gpui and gpui-component move together.

## Affected contracts

[Design](../design.md), [sources/manifest.json](../../sources/manifest.json).
