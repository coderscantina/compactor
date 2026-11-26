<div align="center">

# Compactor

**Find what eats your disk, with the keyboard. Get the space back safely.**

A native macOS app that shows where disk space goes and removes what you mark. Size-sorted columns fill in while the scan runs, a basket previews every change before anything is deleted, and developer clutter like `node_modules` and `target` is tagged for you. Written in Rust with gpui. Everything runs on your Mac.

[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/coderscantina/compactor)](https://github.com/coderscantina/compactor/releases/latest)
[![macOS 14+ on Apple Silicon](https://img.shields.io/badge/macOS-14%2B%20Apple%20Silicon-lightgrey?logo=apple)](#install)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](#build-from-source)

[Why Compactor](#why-compactor) · [Keyboard](#keyboard) · [Install](#install) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

<img src="docs/assets/scan-window.png" alt="Compactor scan window: size-sorted columns with bars, the basket on the right" width="820">

</div>

Your disk is full, and you want to know why in the next ten seconds. Compactor scans a drive or a folder, lists the biggest things first, and lets you walk down into them without lifting your hands from the keyboard. Mark what you don't need, check the preview, apply.

It is inspired by OmniDiskSweeper, which did this job well for years. Compactor is a new, open source take on it, aimed at developers first.

## Why Compactor

- **Columns sorted by size.** Miller columns, largest first, with a bar on every row showing its share of the parent. Size is the only sort order. You see the answer without choosing a view.
- **Rows appear while the scan runs.** The scan streams into the window and the numbers grow in place. You can start digging before it finishes.
- **Nothing is deleted by one key.** Space marks an item and puts it in the basket on the right. The basket previews the change: what is removed, where it goes (Trash or permanent), how much it frees, and which items changed this week. Nothing happens until you review and apply, and the result shows the free space before and after.
- **It knows what is safe to rebuild.** Folders like `node_modules`, Rust `target`, Xcode DerivedData, package caches and anything tagged with `CACHEDIR.TAG` get a tag. One lens lists every match in the scan by size, with the total and when each was last used. A second lens lists the largest files, filtered by age if you like.
- **Honest numbers.** Sizes are space on disk, and one key switches to logical size. Hard links and APFS clones count once, so a folder of pnpm projects shows what deleting it frees. The volume header shows used, free and purgeable, and the root column has a row for space the scan could not account for.
- **Keyboard first.** Arrows or `hjkl`, Space to mark, `/` to filter, `Cmd+F` to fuzzy find across the whole scan, and a command palette that lists every action with its shortcut.
- **Small and private.** One 16 MB app, no daemon, no menu bar item, no background work when no window is open. No telemetry and no crash reporting. Scan data stays in memory and is never written to disk; a log of what Apply removed is written only if you switch it on. The only network request is the daily release check, which you can switch off.

<table>
  <tr>
    <td><img src="docs/assets/reclaimable-lens.png" alt="The reclaimable lens: every rebuildable folder in the scan, sorted by size, with its rule and path"></td>
    <td><img src="docs/assets/basket-review.png" alt="The basket review: what goes to the Trash, how much it frees now and after emptying the Trash"></td>
  </tr>
  <tr>
    <td align="center">The reclaimable lens, <code>Cmd+L</code></td>
    <td align="center">Reviewing the basket, <code>Cmd+Enter</code></td>
  </tr>
</table>

## Keyboard

One key map, shown in the command palette, on the keys card (`?`) and in the strip at the bottom of every window. Single letters act only while a column or the basket has focus, never in a text field.

| Key | Action |
| --- | --- |
| Up, Down, `k`, `j` | Move in the column |
| Right, `l`, Enter | Open the folder in the next column |
| Left, `h` | Back to the parent column |
| Space | Mark or unmark for the basket |
| `Y`, `Cmd+Y` | Quick Look |
| `/` | Filter the current column |
| `Cmd+F` | Fuzzy find in the whole scan |
| `Cmd+Shift+G` | Go to path |
| `Cmd+K` | Command palette |
| `B` | Move focus to the basket and back |
| `Cmd+Enter` | Review and apply the basket |
| `R` | Rescan the selected item or folder |
| `Cmd+Shift+R` | Rescan the whole window |
| `Cmd+R` | Reveal in Finder |
| `Cmd+T` | Open in terminal |
| `Cmd+C` | Copy path |
| `Cmd+Shift+C` | Copy a summary of the current column |
| `Cmd+I` | Toggle space on disk and logical size |
| `Cmd+L` | Reclaimable lens |
| `Cmd+Shift+L` | Largest files lens, `A` there cycles the age filter |
| `Cmd+N` | Show the picker |
| `Cmd+O` | Choose a folder to scan |
| `Cmd+Shift+Right`, `Cmd+Shift+Left` | Widen or narrow the focused column |
| `?` | Show every key |
| Esc | Close the topmost thing: keys card, palette or dialog, then lens, then filter |

The map is in the [design doc](docs/design.md#key-map).

## Reclaimable rules

Compactor ships with rules for folders that a tool can rebuild or download again. You add your own in `~/.config/compactor/rules.toml`:

```toml
[[rule]]
label   = "Rust build output"
match   = "target"
sibling = "Cargo.toml"

[[rule]]
label = "Nuxt cache"
match = ".nuxt"

[[disable]]
match   = "vendor"
sibling = "composer.json"
```

- `match` is a directory name, a glob like `cmake-build-*`, or a path starting with `~/`.
- `sibling` is optional. It names a file that must sit next to the match, so `target` only counts beside `Cargo.toml`.
- Your rules are added to the built-in ones. A `[[disable]]` entry switches off the built-in rule with the same `match` and `sibling`. A broken file is reported with its line number, and the scan runs with the built-in rules only.

Docker's disk image and `~/Library/Caches` as a whole are not built in. Removing them can lose data or break running apps. The full format and the built-in list are in the [rules contract](docs/contracts/rules.md).

## Permissions and the root helper

macOS keeps some folders from other apps, such as Mail and Messages, behind Full Disk Access. Compactor does not ask for it up front. A scan reads what it can and marks blocked folders with a lock. One hint offers to open the Full Disk Access settings pane.

Some folders stay blocked even then, because root or another user owns them. For those, Compactor can install a small helper that runs as root. It is optional and off until you need it:

- Nothing is installed at first launch. The app offers the helper after a scan that hit folders Full Disk Access doesn't cover, and enabling it shows one admin password prompt.
- The helper answers two requests: read a directory's entries, and delete the paths you applied in the basket. It never returns file contents.
- Deleting through the helper is permanent, and the basket preview says so. Every Apply that holds root-owned items asks for an administrator's password or Touch ID once, as `sudo` would. Removing your own files never asks.
- It accepts connections only from the signed Compactor app, refuses protected paths such as `/System` and the volume root, and exits when idle.
- A switch in settings removes it, which asks for the password once more to remove its entry from the authorization database. Deleting the app leaves nothing running.

The helper's request list is closed on purpose. The details are in the [helper protocol](docs/contracts/helper-protocol.md) and the [decision record](docs/decisions/0003-permissions-and-root-helper.md).

## Install

Compactor needs macOS 14 or newer and an Apple Silicon Mac. Download the signed and notarized DMG from [GitHub Releases](https://github.com/coderscantina/compactor/releases), or install it with Homebrew:

```sh
brew install coderscantina/tap/compactor
```

`brew uninstall compactor` also removes the root helper's registration. Nothing is published to crates.io.

The app asks GitHub for the latest release at most once a day and, if there is a newer one, shows a quiet line with a download link in the picker and in settings. The request is one HTTPS call to the GitHub API and carries nothing about you or your disk. A switch in settings turns it off, and then no request is made.

## Build from source

You need macOS 14 or newer, Xcode's command line tools and rustup. The toolchain is pinned in `rust-toolchain.toml`.

```sh
git clone https://github.com/coderscantina/compactor.git
cd compactor
cargo run --release -p compactor-app            # opens the picker
cargo run --release -p compactor-app -- ~/Development   # scans a folder right away
scripts/bundle.sh                               # builds dist/Compactor.app, signed ad hoc
```

`scripts/bundle.sh --sign` signs with a Developer ID from your keychain. The checks are `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.

## Performance

Measured on an M1 Pro, warm cache, with the machine under load: a generated tree of one million entries scans in about 2.7 seconds, the first rows are on screen within a few milliseconds, and the scan holds 52 to 71 MB per million entries. The targets are first rows within 100 ms, at most 100 MB per million entries and an app binary of at most 20 MB. The numbers and how they were taken are in the [scanner evidence report](docs/evidence/m02-scanner.md).

## Not planned yet

Out of scope for now: treemap views, saved scans, live updates from FSEvents, Time Machine snapshots, duplicate detection, app uninstalling, a TUI, Linux and Windows. The [technical briefing](docs/technical-briefing.md) has the full list.

## Contributing

Bug reports and pull requests are welcome. Start with the [contributing guide](CONTRIBUTING.md). It covers the gitmoji commit format, how to test code that deletes, and how we handle AI-assisted work. The [development docs](docs/README.md) hold the briefing, the contracts and the decisions.

- [GitHub Issues](https://github.com/coderscantina/compactor/issues/new/choose) for bugs and feature requests

Please report vulnerabilities privately, as described in the [security policy](SECURITY.md).

## License

Compactor is licensed under the [MIT license](LICENSE).

---

<div align="center">
  <p>Maintained by <a href="https://github.com/badmike">badmike</a></p>
</div>
