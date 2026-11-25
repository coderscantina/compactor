# Compactor agent guide

Compactor is a native macOS app (Rust, gpui) that shows where disk space goes and removes what the user marks. It is for people who run out of space, developers first, and is an open source (MIT) replacement for OmniDiskSweeper. Bundle identifier `com.coderscantina.compactor`.

## Start here

Read [docs/README.md](docs/README.md) and follow its reading order. The technical briefing owns scope, the milestone index owns sequence and status, and the development workflow owns how you take, change and hand back work. Read [docs/STATUS.md](docs/STATUS.md) before starting.

## Rules that apply to every task

- Work from an assigned milestone or brief. Before editing, state the files you own, the interface you consume, the behavior you add and the check that proves it.
- Stay inside your file ownership. Changes to shared files (workspace `Cargo.toml`, the contracts, design tokens, the built-in rule list, the key map) go to their owner as a request.
- Deleting is tested on generated trees in a temp directory only. Never apply a basket, call the trash or the helper's delete request on Mike's real files. Scanning real folders is fine, it only reads.
- Never install or register the root helper on Mike's machine without his go. It asks for an admin password.
- Never sign anything with the production identifiers (`com.coderscantina.compactor`, `com.coderscantina.compactor.helper`) except through `scripts/bundle.sh`. A signed copy of a test binary under those names would talk to the real helper for good. Tests sign with the test identifiers of the helper's `test-trust` feature, as `crates/compactor-helper/tests/trust.sh` does.
- Scope changes, relaxed targets and anything touching privacy, signing or the helper's request list go to Mike. Routine choices inside the contract are yours.
- A subagent in its own worktree commits its checked task to its task branch. Everything else waits until Mike asks for a commit.
- Hand back with the [completion report](docs/development-workflow.md#completion-report).

## Checks

Run the checks for the paths you changed. The toolchain is pinned in `rust-toolchain.toml`. In a worktree, set `CARGO_TARGET_DIR=$HOME/.cache/compactor-target` so worktrees share one build.

- Rust: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. The debug-only features get their own lint run: `cargo clippy -p compactor-app --all-targets --features control -- -D warnings` and `cargo clippy -p compactor-helper --all-targets --features test-trust -- -D warnings`
- Helper trust: `crates/compactor-helper/tests/trust.sh` runs the helper as a per-user launchd job, no root, and boots it out afterwards. It needs a Developer ID identity in the keychain and takes about two minutes
- File icons: `bun scripts/material-icons.ts` regenerates `crates/compactor-app/src/material/table.rs` and `crates/compactor-app/assets/material-icons/` from the Material Icon Theme checkout in `.sources/vscode-material-icon-theme` (clone it at the tag in `sources/manifest.json`). The build itself needs neither Bun nor the checkout
- Fixtures: `scripts/fixtures.sh [correctness|capacity|all]` writes the test trees to `$COMPACTOR_FIXTURES`, default `$HOME/.cache/compactor-fixtures`. Tests that need them are `#[ignore]`d: run them with `COMPACTOR_FIXTURES=$HOME/.cache/compactor-fixtures cargo test -p compactor-scan -- --ignored`. After editing the generator, run `shellcheck scripts/fixtures.sh`

Documentation names a command only after the code adds it.

## Demo

- Build and run: `cargo run -p compactor-app -- <folder>`, or `cargo build --release -p compactor-app` and `$CARGO_TARGET_DIR/release/compactor <folder>`. Without a folder the app opens the picker.
- Data: a read-only scan of a real folder such as `$HOME/Development`, or the generated trees in `$HOME/.cache/compactor-fixtures` (`scripts/fixtures.sh all`). The million-entry tree is `capacity`. Anything that deletes runs on generated trees only.
- Preferences: every manual run, demo and screenshot sets `COMPACTOR_PREFS_DIR` to a temporary folder, so it never reads or writes the real file in `~/Library/Application Support/com.coderscantina.compactor/`.
- Driving it from a terminal: build with `--features control` (`cargo run -p compactor-app --features control -- <folder>`, or `cargo build --release -p compactor-app --features control`), then `COMPACTOR_CONTROL=1` prints a socket path on stderr. Without the feature the channel isn't compiled in, and `scripts/bundle.sh` refuses a binary that has it. Send one line per request (`windows`, `picker`, `settings`, `scan <path>`, `keys <id> j l cmd-i`, `mouse <id> down 252 300`, `size <id> 720 420`, `appearance dark`, `accent cyan`, `state <id>`, `screenshot <id> <file.png>`), for example with a few lines of Python over `AF_UNIX`. The requests are documented in `crates/compactor-app/src/control.rs`. `mouse` sends synthetic events in window points; `state` reports the column widths.

- Scanner benchmark: `cargo run --release -p compactor-scan --example bench -- <path>` prints timings, memory and totals, never file names. Use the capacity fixture, or a real folder read-only.

## Gotchas

One line for each trap that cost an agent time and that no config reveals.

- gpui comes from the crates.io `gpui-pre` snapshot, as in Shot Studio. Adding gpui from Zed git next to a component library builds a second, incompatible gpui.
- APFS only leaves a hole in a sparse file when the file is larger than 16 MiB. Smaller "sparse" test files are fully allocated.
- `/` and `/System/Volumes/Data` share one device id and `/Users` is the same inode in both. See the boundaries in the scan model.
- Only `ATTR_DIR_MOUNTSTATUS` tells a mount point from its parent: `/System/Volumes/Data`, `/dev` and autofs mounts report the device id of the directory they sit in.
- Worktrees that share `CARGO_TARGET_DIR` overwrite each other's `compactor-scan` artifacts, because Cargo hashes the workspace-relative path. When two worktrees change the same crate, give each its own target directory, or tests run the other worktree's code.
- `pti_resident_size` undercounts under memory pressure, because macOS compresses idle pages. Measure memory with `ri_phys_footprint` from `proc_pid_rusage`, as the bench does.

## Writing

Plain words, sentence case headings, straight quotes, no em dashes. Gitmoji commits with a lowercase plain-language subject, for example `✨ count hard-linked files once per scan`.
