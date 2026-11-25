# Reclaimable rules

This contract owns how Compactor recognises folders that can be regenerated, and the file format users extend it with. The format is public once released: changes to it must keep existing files working.

## What a rule is

A rule marks a directory as reclaimable. It has:

- `label`: what the user sees, for example "Rust build output".
- `match`: a directory name or a glob against the name, for example `target` or `cmake-build-*`. It can also be a path that starts with `~/`, for example `~/Library/Developer/Xcode/DerivedData`, which matches that one directory.
- `sibling` (optional): a file or directory name that must exist next to the match. `target` only counts next to `Cargo.toml`.

A rule matches directories only. Once a directory matches, the scan does not look for further matches inside it, so a `node_modules` inside a `node_modules` is one item. A rescan of a folder inside a match finds no matches either. The scan root itself is never matched.

The sibling is looked up in the listing the scanner reads anyway. A directory with more than 4,096 entries is read in chunks: there the sibling is found in the same or an earlier chunk, and a sibling that comes in a later chunk than the match is missed.

## File format

User rules live in `~/.config/compactor/rules.toml`:

```toml
[[rule]]
label   = "Rust build output"
match   = "target"
sibling = "Cargo.toml"

[[rule]]
label = "Nuxt cache"
match = ".nuxt"
```

- The file is read at the start of every scan and rescan. `COMPACTOR_RULES_FILE` names another file, for tests and demos.
- Tags outside a rescanned folder keep the rule they were matched with. When the file changed in between, a full rescan applies it everywhere.
- User rules are added to the built-in rules. A user rule with the same `match` and `sibling` as a built-in one replaces its label. When several rules match one directory, a user rule wins over a built-in one.
- `match` is a name, a glob with `*` and `?` on the name only, or a `~/` path. A `match` with another `/`, or a glob in a `~/` path, is an error. `sibling` is a single name.
- A file that doesn't parse, or a rule with an unknown key or a missing `label` or `match`, is reported in the app with the line number. The scan then runs with the built-in rules only.
- There is no way to switch off a built-in rule in the first release.

## Built-in rules

The built-in rules are written in the same format and compiled into the app. The app can show them as a reference. Milestone 05 owns the list. It starts with:

| Label | Match | Sibling |
| --- | --- | --- |
| Node modules | `node_modules` | `package.json` |
| Rust build output | `target` | `Cargo.toml` |
| Xcode derived data | `~/Library/Developer/Xcode/DerivedData` | |
| Xcode device support | `~/Library/Developer/Xcode/iOS DeviceSupport` | |
| Simulator caches | `~/Library/Developer/CoreSimulator/Caches` | |
| Cargo registry cache | `~/.cargo/registry` | |
| npm cache | `~/.npm/_cacache` | |
| pnpm store | `~/Library/pnpm/store` | |
| Bun cache | `~/.bun/install/cache` | |
| Homebrew cache | `~/Library/Caches/Homebrew` | |
| Gradle caches | `~/.gradle/caches` | |
| Nuxt build output | `.nuxt` | `package.json` |
| Next build output | `.next` | `package.json` |
| Python bytecode cache | `__pycache__` | |
| Python virtual environment | `.venv` | |
| Composer vendor | `vendor` | `composer.json` |

One built-in rule exists per row. The source is `crates/compactor-scan/src/rules/builtin.toml`, with a comment on why deleting each folder is safe. `.venv` has no sibling: projects declare dependencies in `pyproject.toml`, `requirements.txt` or `setup.py`, and a single `sibling` can't name them all. `~/Library/Developer/Xcode/iOS DeviceSupport` and `~/.gradle/caches` are the tools' documented default locations and only exist once a device or Gradle was used.

A rule is built in only when deleting the directory loses nothing a tool can't rebuild or download again. Docker's disk image, user caches in general and `~/Library/Caches` as a whole are left out: removing them can lose data or break running apps.

## How matches are used

- A matched directory shows its label as a quiet tag in the columns.
- The reclaimable lens lists every match of the scan by size with the total.
- Items marked from the lens default to permanent delete in the basket, see [0004](../decisions/0004-staging-basket-with-preview-and-apply.md).
- The reclaimable total is the sum of the matches' sizes. Since matches never nest, nothing counts twice.
