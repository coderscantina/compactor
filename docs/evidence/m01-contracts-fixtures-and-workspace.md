# Milestone 01 evidence: contracts, fixtures and workspace

Recorded 2026-11-25 on branch `t3/scaffold-compactor-workspace`, source revision `d3bf9b5`.

## Machine and versions

- MacBook Pro, Apple M1 Pro, 10 cores, 32 GB, internal APFS SSD, macOS 27.0.1 (26A434), Xcode 27.2 with the Metal toolchain.
- Rust 1.100.0 through rustup, pinned in `rust-toolchain.toml`. Shot Studio last built with 1.100.0. Its Homebrew install is gone, so the toolchain was installed with `rustup toolchain install 1.100.0`.
- `gpui-pre =0.3.14` and `gpui-pre-platform =0.3.14` (Zed `f126950`), `gpui-component =0.11.0` (gpui-kit `e97fe43`). `Cargo.toml`, `Cargo.lock` and `sources/manifest.json` name the same versions.

## Pins

The newest pair on crates.io built on the first try: gpui-component 0.11.0 requires gpui-pre `=0.3.14`. The fallback to Shot Studio's `0.3.11` / `0.9.0` was not needed. No `runtime_shaders` feature: this machine has the Metal toolchain, and CI downloads it when missing.

## Binary sizes for 0009

Release profile (`debug = "line-tables-only"`), `cargo build --release -p compactor-app`, the same empty window in both builds:

| Build | Binary | Stripped |
| --- | --- | --- |
| With gpui-component (`init` and one `Label`, window wrapped in `Root`) | 22,729,864 bytes | 15,301,256 bytes |
| Raw gpui only | 10,335,400 bytes | 7,084,744 bytes |
| Difference | 12,394,464 bytes | 8,216,512 bytes |

gpui-component doubles the binary. `gpui_component::init` registers every widget family, so most of the cost is paid once whatever widgets the app uses. The variant without it was built from a scratch copy of the workspace and is not committed.

## Window

`cargo run -p compactor-app` opened a 1100x700 window titled "Compactor" with rendered text. Cmd+Q quit the process. In a second run, clicking the window's close button quit the process, because the last window closed. Checked with AppleScript keystrokes and a screenshot, not in CI.

## Fixtures

`scripts/fixtures.sh all` with `COMPACTOR_FIXTURES=$HOME/.cache/compactor-fixtures`:

| Group | Disk | Logical | Entries | Blocked |
| --- | --- | --- | --- | --- |
| blocked | 4096 | 3000 | 4 | 1 |
| capacity | 37658624 | 26772500 | 1001010 | 0 |
| deep | 12288 | 5555 | 66 | 0 |
| links | 24576 | 15300 | 8 | 0 |
| names | 32768 | 8440 | 10 | 0 |
| rules | 90112 | 56540 | 30 | 0 |
| sparse | 57344 | 100683489 | 4 | 0 |
| symlinks | 4096 | 2037 | 7 | 0 |

- The correctness groups take under a second, the capacity tree 1 minute 52 seconds.
- A second full run into another directory gave the same `manifest.tsv` and the same listing of type, size and path for every entry. Running again over existing output skips every group.
- The expected totals come from BSD `find` and `stat` (inodes counted once), independent of the scanner.
- APFS leaves a hole in a sparse file only when it is larger than 16 MiB. Smaller holes are filled with blocks, so the sparse fixtures use 32 and 64 MiB files.

## Checks

| Command | Result |
| --- | --- |
| `cargo fmt --all --check` | pass |
| `cargo clippy --workspace --all-targets -- -D warnings` | pass |
| `cargo test --workspace` | pass: 5 unit, 6 integration, 1 doc test, 1 ignored |
| `COMPACTOR_FIXTURES=… cargo test -p compactor-scan --test walk -- --ignored` | pass: all 8 groups equal the manifest in both size modes, item and blocked counts, including the million-entry tree (6.7 s in a debug build) |
| `shellcheck scripts/fixtures.sh` | pass |
| fresh `git clone` then `cargo build --workspace --locked` and `cargo test --workspace --locked` | pass |

## Not verified

- CI: the workflow in `.github/workflows/ci.yml` has not run, because the branch is not pushed. The Metal toolchain step and the `rustup toolchain install` step are untested on a GitHub runner.
- A nested mount point fixture: making one needs `hdiutil attach` on every test run. Other volume rows are tested only on built trees.
- Paths longer than `PATH_MAX`: the milestone 01 walker reads by full path and would mark such directories blocked. No fixture covers it yet.
- Purgeable space: `Volume::purgeable` is `None` until it is read from the volume's resource values.
