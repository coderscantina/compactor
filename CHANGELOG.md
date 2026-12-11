# Changelog

All notable changes to Compactor are documented here.
Commits follow the [Gitmoji](https://gitmoji.dev/) convention.

## 26.12.11

### Fixes

- 🐛 stop scans from downloading cloud-only folders and hanging the window
- 🐛 open quick look outside gpui's event handling
- 🐛 raise the open file limit so parallel scans don't mark folders blocked
- 🐛 refresh an open lens when a rescan finishes

### Performance

- ⚡️ shrink tree nodes to 16 bytes with directory spans and batched updates
- ⚡️ walk subdirectories via relative openat with bounded fd stack
- ⚡️ page tree arenas in fixed-size chunks to cut peak footprint
- ⚡️ pack find snapshot entries into 12-byte chunks and score in place
- ⚡️ cut per-frame column, lens, basket and icon work

### Other changes

- 📝 note the published 26.11.29 release in the status
- 📝 note the updated cask in the status
- 📝 note the hang fixes and the running perf work in the status
- 📝 note the reviewed perf branch in the status

## 26.11.29

A round of usability fixes across the scan window, the basket and the review.

- The review states what an Apply frees as space on disk, and says "at most" when a hard link or clone elsewhere keeps the blocks. The result leads with what was deleted.
- An emptied basket starts over with the Trash, and the review explains that reclaimable folders are deleted for good.
- Folders the scan hasn't read show a dash instead of 0 bytes, and figures and rows hold still while a folder is rescanned.
- The keys card, the review and the basket work fully from the keyboard, also in a small window. A jump shows the selected row in every column.
- Go to path replaces its prefill when a new path is typed, and offers to scan a folder outside the current scan.
- Failures that went unnoticed now show an alert, and an empty filter or folder says so.

### Interface

- 🚸 fix what the first UX council round found
- 🚸 fix what the second UX council round found
- 🚸 fix what the third UX council round found
- 🚸 fix what the fourth UX council round found
- 🚸 fix what the fifth UX council round found

### Other changes

- 📝 note the 26.11.27 release in the status
- 📝 note the published 26.11.27 release in the status
- 📝 note the UX council branch in the status

## 26.11.27

### Features

- ✨ count APFS clones once and keep each entry's modification time
- ✨ recognise more rebuildable folders, tagged caches and switched-off rules
- ✨ add the largest files lens, basket insight and the deletion log

### Performance

- ⚡ cut memory for hard links and full clones
- ⚡ shrink the node to 40 bytes and store repeated names once
- ⚡ keep the name lookup in a compact set for the tree's life
- ⚡ build the release with one codegen unit
- ⚡ embed the material icons deflated
- ⚡ look up clone groups in a compact index set
- ⚡ skip the visited-directory record on APFS
- ⚡ match each distinct name once in find

### Other changes

- 📝 note the second cut of 26.11.26 in the status
- 📝 note the published release in the status
- 📝 note milestone 10 and the running performance agent in the status
- 📝 note the finished performance branch in the status
- 📝 note the merged milestone 10 and scan footprint work
- 📝 record the 40-byte node and the name set measurements
- 📝 note the merged 40-byte node work
- ➖ draw the root, dialog and tooltip without gpui-component
- 📝 record dropping gpui-component and the binary sizes
- 📝 record the third footprint round

## 26.11.26

The first release of Compactor, a native macOS app that shows where disk space goes and removes what you mark.

- Size-sorted Miller columns that fill in while the scan runs, with space on disk or logical size and hard links counted once.
- A basket that previews every change and moves items to the Trash, or deletes them for good when you switch it.
- Tags for folders a tool can rebuild, such as `node_modules`, Rust `target`, `.venv` and package caches, a lens that lists them by size, and your own rules in `~/.config/compactor/rules.toml`.
- Fuzzy find over the whole scan, go to path, a column filter, a command palette and a keys card. Everything works from the keyboard.
- An optional root helper for folders only root can read or remove. Every Apply that removes root-owned items asks for an administrator's password.
- A daily check for a newer release, which you can switch off.

Requires macOS 14 or newer on Apple Silicon.
