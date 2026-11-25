#!/usr/bin/env bash
# Generates the test trees for the scanner and the app.
#
#   scripts/fixtures.sh [correctness|capacity|all]
#
# Output goes to $COMPACTOR_FIXTURES, default $HOME/.cache/compactor-fixtures, never into the
# repo. Each group is one directory. A group that already exists is skipped, so delete it to
# rebuild it. The blocked group holds a chmod 000 directory: run `chmod -R u+rwx` on the output
# before deleting it.
#
# Correctness groups, small trees with known totals:
#   links    hard links in one directory and across directories, three paths to one file
#   symlinks links to a file, to a directory, a dangling link and a loop, never followed
#   sparse   sparse files, much larger in logical size than on disk
#   blocked  an unreadable directory next to readable ones
#   rules    rule matches with and without their sibling, nested node_modules
#   deep     64 levels of nesting
#   names    a 255 byte name, unicode in NFC and NFD, spaces, a newline, a leading dash
# Capacity group:
#   capacity 1,001,010 entries: 10 x 100 directories of 1,000 files, five with content each
#
# manifest.tsv declares per group: name, space on disk, logical size, entries below the root and
# blocked directories, as the scan model counts them: hard links once, symlinks as the link,
# directories with their own allocation on disk and zero logical size, nothing inside or of a
# blocked directory. rules.expected lists the directories the built-in rules should match.
set -euo pipefail

export LC_ALL=C
# The BSD tools of macOS, also where GNU coreutils come first in PATH.
FIND=/usr/bin/find
STAT=/usr/bin/stat

OUT=${COMPACTOR_FIXTURES:-$HOME/.cache/compactor-fixtures}
EXPECTED=$OUT/.expected

MODE=all
for arg in "$@"; do
  case $arg in
    correctness | capacity | all) MODE=$arg ;;
    *) echo "usage: scripts/fixtures.sh [correctness|capacity|all]" >&2; exit 2 ;;
  esac
done

mkdir -p "$OUT" "$EXPECTED"

# Writes $2 bytes of repeating text to file $1.
bytes() { head -c "$2" < <(yes compactor) > "$1"; }

# Prints the expected totals of tree $1: disk, logical, items, blocked, tab separated.
totals() {
  local root=$1 files dirs items blocked
  # Readable directories, then everything else once per inode. find reports the unreadable
  # directory's contents as errors, which are expected.
  dirs=$({ "$FIND" "$root" -type d -perm -0400 -exec "$STAT" -f '%b' {} + 2>/dev/null || true; } |
    awk '{ d += $1 * 512 } END { printf "%d", d }')
  files=$({ "$FIND" "$root" ! -type d -exec "$STAT" -f '%i %b %z' {} + 2>/dev/null || true; } |
    sort -u | awk '{ d += $2 * 512; l += $3 } END { printf "%d %d", d, l }')
  items=$({ "$FIND" "$root" -mindepth 1 -print0 2>/dev/null || true; } | tr -dc '\0' | wc -c)
  blocked=$({ "$FIND" "$root" -type d ! -perm -0400 -print0 2>/dev/null || true; } | tr -dc '\0' | wc -c)
  read -r disk logical <<< "$files"
  printf '%d\t%d\t%d\t%d\n' $((disk + dirs)) "$logical" "$items" "$blocked"
}

# Builds group $1 with function $2 in a temporary directory, records its totals and moves it in
# place. Skips groups that exist.
group() {
  local name=$1 build=$2 tmp=$OUT/.tmp-$1
  if [[ -d $OUT/$name && -f $EXPECTED/$name ]]; then
    echo "skip $name"
    return
  fi
  echo "build $name"
  [[ -e $tmp ]] && chmod -R u+rwx "$tmp" && rm -rf "$tmp"
  [[ -e $OUT/$name ]] && chmod -R u+rwx "$OUT/$name" && rm -rf "${OUT:?}/$name"
  mkdir -p "$tmp"
  (cd "$tmp" && "$build")
  printf '%s\t%s\n' "$name" "$(totals "$tmp")" > "$EXPECTED/$name"
  mv "$tmp" "$OUT/$name"
}

build_links() {
  mkdir a b
  bytes a/one 10000
  ln a/one a/one-again
  ln a/one b/one-elsewhere
  bytes a/single 5000
  bytes b/pair 300
  ln b/pair b/pair-link
}

build_symlinks() {
  mkdir dir
  bytes dir/file 2000
  ln -s dir/file to-file
  ln -s dir to-dir
  ln -s does-not-exist dangling
  ln -s loop-b loop-a
  ln -s loop-a loop-b
}

build_sparse() {
  # One byte at 64 MiB: a single block on disk.
  dd if=/dev/zero of=hole-64m bs=1 count=1 seek=$((64 * 1024 * 1024)) 2> /dev/null
  # 8 KiB of data in the middle of 32 MiB. APFS fills holes up to 16 MiB with blocks.
  dd if=/dev/zero of=middle-32m bs=1 count=1 seek=$((32 * 1024 * 1024 - 1)) 2> /dev/null
  bytes data-8k 8192
  dd if=data-8k of=middle-32m bs=8192 seek=2000 conv=notrunc 2> /dev/null
  bytes dense 12000
}

build_blocked() {
  mkdir -p open/inner locked/inside
  bytes open/inner/file 3000
  bytes locked/inside/hidden 50000
  bytes locked/hidden 7000
  chmod 000 locked
}

build_rules() {
  mkdir -p rust/target/debug decoy/target node/node_modules/a/node_modules/b lonely/node_modules \
    py/__pycache__ py/.venv/lib php/vendor/x
  bytes rust/Cargo.toml 100
  bytes rust/target/debug/app 40000
  bytes decoy/target/keep 1000
  bytes node/package.json 200
  bytes node/node_modules/a/package.json 50
  bytes node/node_modules/a/node_modules/b/index.js 9000
  bytes lonely/node_modules/orphan.js 600
  bytes py/__pycache__/m.pyc 700
  bytes py/.venv/lib/site.py 800
  bytes php/composer.json 90
  bytes php/vendor/x/lib.php 4000
  cat > ../.rules-expected <<'EOF'
rust/target	Rust build output
node/node_modules	Node modules
py/__pycache__	Python bytecode cache
py/.venv	Python virtual environment
php/vendor	Composer vendor
EOF
}

build_deep() {
  local dir=. level
  for level in $(seq -w 1 64); do
    dir=$dir/level-$level
  done
  mkdir -p "$dir"
  bytes "$dir/bottom" 1234
  bytes level-01/top 4321
}

build_names() {
  mkdir nfc nfd
  bytes "$(printf 'n%.0s' $(seq 1 255))" 255
  bytes "$(printf '日%.0s' $(seq 1 85))" 85
  bytes "nfc/Caf$(printf '\xc3\xa9')" 1100
  bytes "nfd/Cafe$(printf '\xcc\x81')" 1200
  bytes "with spaces and 🎉" 1300
  bytes "$(printf 'line\nbreak')" 1400
  bytes ./-rf 1500
  bytes .hidden 1600
}

build_capacity() {
  local top dir n
  for top in $(seq -w 0 9); do
    for dir in $(seq -w 0 99); do
      mkdir -p "t$top/d$dir"
      (cd "t$top/d$dir" && touch f{000..999})
      for n in 1 2 3 4 5; do
        bytes "t$top/d$dir/f00$n" $(((10#$top * 100 + 10#$dir) * 7 % 4000 * n + 1))
      done
    done
  done
}

if [[ $MODE == correctness || $MODE == all ]]; then
  group links build_links
  group symlinks build_symlinks
  group sparse build_sparse
  group blocked build_blocked
  group rules build_rules
  group deep build_deep
  group names build_names
  [[ -f $OUT/.rules-expected ]] && mv "$OUT/.rules-expected" "$OUT/rules.expected"
fi
if [[ $MODE == capacity || $MODE == all ]]; then
  group capacity build_capacity
fi

cat "$EXPECTED"/* > "$OUT/manifest.tsv"
echo "wrote $OUT/manifest.tsv"
