#!/usr/bin/env bash
# Cuts a release from main: sets today's CalVer version (YY.M.D) in Cargo.toml, writes a
# CHANGELOG.md section, commits "🔖 release YY.M.D", tags vYY.M.D and builds the notarized DMG
# with scripts/bundle.sh. It never pushes or publishes: it prints the commands for that.
#
#   ./release.sh --keychain-profile=NAME                 release, after a confirmation
#   ./release.sh --keychain-profile=NAME highlights.md   put a hand-written summary above the commits
#   ./release.sh --dry-run                               print the version and section, change nothing
#   ./release.sh --yes ...                               skip the confirmation
#
# The changelog section lists the gitmoji commits since the last tag. The first release has no
# tag to start from, so it takes the highlights file only. NAME is a notarytool keychain profile,
# stored once with `xcrun notarytool store-credentials NAME`.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

CHANGELOG=CHANGELOG.md
REPO=coderscantina/compactor

fail() {
  echo "release: $*" >&2
  exit 1
}

dry_run=false
assume_yes=false
highlights=""
profile=""
for arg in "$@"; do
  case "$arg" in
    --dry-run) dry_run=true ;;
    --yes | -y) assume_yes=true ;;
    --keychain-profile=*) profile=${arg#*=} ;;
    -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    -*) fail "unknown option $arg. See ./release.sh --help." ;;
    *)
      [ -z "$highlights" ] || fail "only one highlights file, got $highlights and $arg"
      [ -f "$arg" ] || fail "no such highlights file: $arg"
      highlights="$arg"
      ;;
  esac
done

# A second release on the same day is YY.M.D.2, then .3. Cargo takes only semver, so the crate
# version spells it YY.M.D-2 and the tag vYY.M.D-2.
day=$(date +%y.%-m.%-d)
earlier=$(git tag -l "v$day" "v$day-*" | wc -l | tr -d ' ')
if [ "$earlier" -eq 0 ]; then
  version=$day
  crate_version=$day
else
  version="$day.$((earlier + 1))"
  crate_version="$day-$((earlier + 1))"
fi
tag="v$crate_version"
last_tag=$(git describe --tags --abbrev=0 --match 'v[0-9]*.[0-9]*.[0-9]*' 2>/dev/null || true)

features='✨|🎉'
fixes='🐛|🚑|🩹'
performance='⚡'
security='🔒|🔐|🛂'
interface='💄|♿|🌐|💬|🚸'

# Prints a changelog group: the subjects whose gitmoji matches the pattern.
group() {
  local lines
  lines=$(printf '%s\n' "$subjects" | grep -E "^($2)" || true)
  if [ -n "$lines" ]; then
    printf '### %s\n\n%s\n\n' "$1" "$(printf '%s\n' "$lines" | sed 's/^/- /')"
  fi
}

if [ -z "$last_tag" ]; then
  [ -n "$highlights" ] || fail "the first release needs a highlights file"
  subjects=""
else
  # Oldest first, without earlier release commits.
  subjects=$(git log --no-merges --reverse --format='%s' "$last_tag"..HEAD | grep -v '^🔖' || true)
  [ -n "$subjects" ] || fail "nothing to release since $last_tag"
fi

section=$(
  printf '## %s\n\n' "$version"
  if [ -n "$highlights" ]; then printf '%s\n\n' "$(cat "$highlights")"; fi
  if [ -n "$subjects" ]; then
    group Features "$features"
    group Fixes "$fixes"
    group Performance "$performance"
    group Security "$security"
    group Interface "$interface"
    others=$(printf '%s\n' "$subjects" | grep -vE "^($features|$fixes|$performance|$security|$interface)" || true)
    if [ -n "$others" ]; then
      printf '### Other changes\n\n%s\n' "$(printf '%s\n' "$others" | sed 's/^/- /')"
    fi
  fi
)

if $dry_run; then
  echo "Would release $version as $tag, since ${last_tag:-the first commit}."
  echo
  printf '%s\n' "$section"
  exit 0
fi

[ -n "$profile" ] || fail "pass --keychain-profile=NAME for notarizing"
[ "$(git branch --show-current)" = main ] || fail "releases are cut from main"
[ -z "$(git status --porcelain --untracked-files=no)" ] || fail "the working tree has uncommitted changes"
git rev-parse --verify --quiet "refs/tags/$tag" >/dev/null && fail "tag $tag already exists"
for tool in cargo perl jq gh; do
  command -v "$tool" >/dev/null || fail "$tool is not installed"
done

printf '%s\n\n' "$section"
echo "Release $version: commit, tag $tag and build the notarized DMG locally."
if ! $assume_yes; then
  [ -t 0 ] || fail "no terminal to confirm. Pass --yes to release without asking."
  read -r -p "Release? (y/n) " reply
  [[ $reply =~ ^[Yy]$ ]] || exit 1
fi

# Until the tag exists, a failure leaves only local changes; say how to drop them.
start=$(git rev-parse HEAD)
tagged=false
on_exit() {
  if [ $? -ne 0 ]; then
    echo "release: stopped. Undo the local changes with:" >&2
    if $tagged; then
      echo "  git tag -d $tag && git reset --hard $start" >&2
    else
      echo "  git reset --hard $start" >&2
    fi
  fi
}
trap on_exit EXIT

perl -0pi -e "s/(\[workspace\.package\]\nversion = )\"[^\"]*\"/\${1}\"$crate_version\"/" Cargo.toml
grep -q "^version = \"$crate_version\"" Cargo.toml || fail "could not set the version in Cargo.toml"
cargo update --workspace --quiet

# The new section goes above the newest one, below the file's introduction.
[ -f "$CHANGELOG" ] || printf '# Changelog\n\nAll notable changes to Compactor are documented here.\nCommits follow the [Gitmoji](https://gitmoji.dev/) convention.\n' > "$CHANGELOG"
section_file=$(mktemp)
printf '%s\n\n' "$section" > "$section_file"
awk 'FNR == NR { section = section $0 "\n"; next }
     !done && /^## / { printf "%s", section; done = 1 }
     { print }
     END { if (!done) printf "\n%s", section }' "$section_file" "$CHANGELOG" > "$CHANGELOG.next"
mv "$CHANGELOG.next" "$CHANGELOG"
rm "$section_file"

git add -- Cargo.toml Cargo.lock "$CHANGELOG"
git commit --quiet -m "🔖 release $version"
git tag -a "$tag" -m "$tag"
tagged=true

scripts/bundle.sh --notarize --keychain-profile="$profile"
dmg="dist/Compactor-$version.dmg"
[ -f "$dmg" ] || fail "no $dmg after bundling"
notes=$(mktemp)
awk -v v="## $version" '$0 == v { on = 1; next } on && /^## / { exit } on { print }' "$CHANGELOG" > "$notes"

echo
echo "Tagged $tag and built $dmg."
echo "sha256 for the cask: $(shasum -a 256 "$dmg" | cut -d' ' -f1)"
echo "Push main and the tag together, then publish the release:"
echo "  git push --atomic origin HEAD:main refs/tags/$tag"
echo "  gh release create $tag $dmg --repo $REPO --title $version --notes-file $notes"
