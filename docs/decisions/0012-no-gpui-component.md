# 0012: no gpui-component

Status: Adopted by Mike on 2026-11-26 ("make the smallest possible build, strip what's possible without sacrificing UX"). Replaces [0009](0009-gpui-component-for-standard-widgets.md).

## Problem

After the own text field of 0009's amendment, the app used five things from gpui-component: the window root, the basket's dialog, `has_active_dialog` and `close_dialog`, one tooltip and the theme glue for them. Switches, menus and the settings page were already custom. `gpui_component::init` still linked the whole library and its dependencies: markdown, html5ever, rust-i18n, jiff, LSP types, ropey, notify, a second resvg and the theme's serde code.

## Choice

The app draws its own root, dialog and tooltip in `crates/compactor-app/src/root.rs`, on raw gpui, with the look gpui-component gave them:

- Root: the window's view, the rem size at `TEXT_BASE`, Geist, the canvas background and text color.
- Dialog: 480 px wide, a tenth of the window down and moved up to a 16 px margin when tall, `float` background, a hairline border, an 8 px radius and the same two-layer shadow. A dimmed backdrop (20% black in dark, 5% in light), a 180 ms fade in and out, focus given back on close, a click on the backdrop closing it when the dialog allows it, and the strip under the title bar moving the window.
- Tooltip: `float` on a hairline border, `TEXT_SM`, the `RADIUS` corners and a medium shadow.

The release profile also builds with one codegen unit, and the Material icons are embedded deflated (`build.rs`) and inflated once with the first icon.

## Measured

Stripped arm64 binary of `compactor`, `cargo build --release`, on 2026-11-26:

| Build | Size |
| --- | --- |
| `main` at `921d4d3` | 15.62 MB |
| One codegen unit | 14.97 MB |
| Without gpui-component | 10.85 MB |
| Icons deflated, 680 to 237 KB | 10.40 MB |

The release build takes about as long as before (3 minutes with one codegen unit against 3 minutes 6 seconds). Inflating the icons costs 680 KB of heap for the app's life.

## Rejected alternatives

- **`opt-level = "s"` or `"z"`**: smaller code, slower scans and drawing.
- **`panic = "abort"`**: drops 1.4 MB of unwind tables, but a panic on the scan thread would end the app. 0008 keeps unwinding.
- **A gpui without its raster image codecs** (about 850 KB: jpeg, webp, exr, tiff and others the app never decodes): only through a patched gpui-pre, a fork to maintain.

## Consequences

- Dialogs no longer stack: opening one replaces the open one. The basket opens one at a time already.
- The tooltip appears without gpui-component's slide between neighbouring triggers.
- Upgrades move gpui alone.

## Affected contracts

[Design](../design.md), [sources/manifest.json](../../sources/manifest.json).
