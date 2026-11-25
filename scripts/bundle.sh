#!/usr/bin/env bash
# Builds dist/Compactor.app from release binaries, and optionally the signed app and the DMG.
#
#   scripts/bundle.sh                       host architecture, signed ad hoc so it launches locally
#   scripts/bundle.sh --universal           arm64 and x86_64 joined with lipo
#   scripts/bundle.sh --sign                Developer ID, hardened runtime, timestamp
#   scripts/bundle.sh --dmg                 also dist/Compactor-<version>.dmg
#   scripts/bundle.sh --notarize            sign, notarize the app and the DMG, staple both
#   scripts/bundle.sh --notarize --keychain-profile=NAME
#                                           the same, with notary credentials from the keychain
#   scripts/bundle.sh --skip-build          bundle the release binaries already built
#
# --sign takes the Developer ID Application identity from MACOS_SIGN_IDENTITY, or the first one
# in the keychain (`security find-identity -v -p codesigning`). --notarize implies --dmg and
# submits to Apple. It takes the credentials from a profile stored once with
# `xcrun notarytool store-credentials NAME`, or else from APPLE_ID, APPLE_TEAM_ID and
# APPLE_APP_PASSWORD, as CI passes them.
#
# The app is not sandboxed and has no entitlements (packaging/macos/entitlements.plist).
# The root helper is built with the app. compactor-helper goes to Contents/MacOS next to the app
# and its launchd plist to Contents/Library/LaunchDaemons, signed under its own identifier before
# the app, with its cdhash added to the plist's spawn constraint.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

APP_NAME=Compactor
HELPER=compactor-helper
HELPER_ID=com.coderscantina.compactor.helper
HELPER_PLIST=$HELPER_ID.plist
OUT=dist
PACKAGING=packaging/macos

fail() {
  echo "bundle: $*" >&2
  exit 1
}

build=true
universal=false
sign=false
dmg=false
notarize=false
profile=
for arg in "$@"; do
  case "$arg" in
    --skip-build) build=false ;;
    --universal) universal=true ;;
    --sign) sign=true ;;
    --dmg) dmg=true ;;
    --notarize) notarize=true ;;
    --keychain-profile=*) profile=${arg#*=} ;;
    -h | --help) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 0 ;;
    *) fail "unknown argument $arg. See scripts/bundle.sh --help." ;;
  esac
done

if $notarize; then
  sign=true
  dmg=true
  if [ -z "$profile" ]; then
    for var in APPLE_ID APPLE_TEAM_ID APPLE_APP_PASSWORD; do
      [ -n "${!var:-}" ] || fail "--notarize needs --keychain-profile=NAME or $var"
    done
  fi
elif [ -n "$profile" ]; then
  fail "--keychain-profile only applies with --notarize"
fi

[ "$(uname -s)" = Darwin ] || fail "the app is bundled on macOS only"

# A same-day release has the crate version YY.M.D-N and the app version YY.M.D.N.
crate_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
[ -n "$crate_version" ] || fail "no version in Cargo.toml"
version=$(printf '%s' "$crate_version" | sed -E 's/^([0-9]+\.[0-9]+\.[0-9]+)-([0-9]+)$/\1.\2/')
target_dir=$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)

if $universal; then
  triples=(aarch64-apple-darwin x86_64-apple-darwin)
else
  triples=("$(rustc -vV | sed -n 's/^host: //p')")
fi

if $build; then
  for triple in "${triples[@]}"; do
    rustup target list --installed | grep -qx "$triple" || rustup target add "$triple"
    cargo build --release --locked -p compactor-app -p compactor-helper --target "$triple"
  done
fi

# Copies one binary into the bundle, joining the architectures with lipo for a universal build.
# Returns 1 when a target has no such binary.
install_bin() {
  local name=$1 dest=$2 triple bins=()
  for triple in "${triples[@]}"; do
    [ -x "$target_dir/$triple/release/$name" ] || return 1
    bins+=("$target_dir/$triple/release/$name")
  done
  if [ "${#bins[@]}" -eq 1 ]; then
    cp "${bins[0]}" "$dest"
  else
    lipo -create "${bins[@]}" -output "$dest"
  fi
  # The release profile keeps line tables for local debugging. The shipped copy drops them and
  # local symbols, which is done before signing because it changes the binary.
  strip -x "$dest"
}

app="$OUT/$APP_NAME.app"
dmg_file="$OUT/$APP_NAME-$version.dmg"
rm -rf "$app" "$dmg_file"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
install_bin compactor "$app/Contents/MacOS/compactor" ||
  fail "no release build of compactor in $target_dir/<target>/release"
sed "s/@VERSION@/$version/g" "$PACKAGING/Info.plist" > "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"
cp "$PACKAGING/AppIcon.icns" "$app/Contents/Resources/"
# The licenses of what the app embeds: MIT and OFL ask for their notice in every copy.
mkdir -p "$app/Contents/Resources/Licenses"
cp LICENSE "$app/Contents/Resources/Licenses/LICENSE-COMPACTOR.txt"
find crates/compactor-app/assets -name 'LICENSE-*' -exec cp {} "$app/Contents/Resources/Licenses/" \;

has_helper=false
if [ -f "$PACKAGING/$HELPER_PLIST" ] && install_bin "$HELPER" "$app/Contents/MacOS/$HELPER"; then
  has_helper=true
  mkdir -p "$app/Contents/Library/LaunchDaemons"
  cp "$PACKAGING/$HELPER_PLIST" "$app/Contents/Library/LaunchDaemons/"
fi

# Debug and test code never ships. The control channel (the app's `control` feature) is the
# only code that reads COMPACTOR_CONTROL, and only the helper's `test-trust` feature compiles in
# the test identifiers, so either string in a binary means the feature was on.
for bin in "$app/Contents/MacOS/"*; do
  if LC_ALL=C grep -qaF COMPACTOR_CONTROL "$bin"; then
    fail "$bin has the control channel. Build without --features control."
  fi
  if LC_ALL=C grep -qaE 'com\.coderscantina\.compactor(\.helper)?\.test' "$bin"; then
    fail "$bin accepts the trust test's identifiers. Build without --features test-trust."
  fi
done

# Ad hoc without --sign: the app launches locally, Gatekeeper still treats it as unsigned.
identity=-
timestamp=--timestamp=none
if $sign; then
  identity=${MACOS_SIGN_IDENTITY:-$(security find-identity -v -p codesigning |
    sed -n 's/^ *[0-9]*) [0-9A-F]* "\(Developer ID Application:.*\)"$/\1/p' | head -n1)}
  [ -n "$identity" ] || fail "no Developer ID Application identity in the keychain, set MACOS_SIGN_IDENTITY"
  timestamp=--timestamp
fi

# Nested code first: codesign seals the bundle over the signed helper. Then the helper's cdhash
# of each architecture goes into its spawn constraint, so launchd runs only this build of the
# helper, never an older signed one copied into the bundle. The app's signature seals the
# plist afterwards.
if $has_helper; then
  codesign --force "$timestamp" --options runtime --identifier "$HELPER_ID" \
    --sign "$identity" "$app/Contents/MacOS/$HELPER"
  daemon_plist="$app/Contents/Library/LaunchDaemons/$HELPER_PLIST"
  plutil -insert SpawnConstraint.cdhash -dictionary "$daemon_plist"
  plutil -insert "SpawnConstraint.cdhash.\$in" -array "$daemon_plist"
  for triple in "${triples[@]}"; do
    arch=${triple%%-*}
    [ "$arch" = aarch64 ] && arch=arm64
    cdhash=$(codesign -dvvv --arch "$arch" "$app/Contents/MacOS/$HELPER" 2>&1 | sed -n 's/^CDHash=//p')
    [ -n "$cdhash" ] || fail "no cdhash for the $arch helper"
    plutil -insert "SpawnConstraint.cdhash.\$in" -data "$(xxd -r -p <<<"$cdhash" | base64)" \
      -append "$daemon_plist"
  done
  plutil -lint -s "$daemon_plist"
fi
codesign --force "$timestamp" --options runtime \
  --entitlements "$PACKAGING/entitlements.plist" --sign "$identity" "$app"
codesign --verify --deep --strict "$app"

# Submits a file to the notary service and waits; the log names any rejected binary.
submit() {
  local auth=(--keychain-profile "$profile")
  [ -n "$profile" ] || auth=(--apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD")
  local result
  result=$(xcrun notarytool submit "$1" "${auth[@]}" --wait --output-format json)
  xcrun notarytool log "$(jq -r .id <<<"$result")" "${auth[@]}" >&2
  [ "$(jq -r .status <<<"$result")" = Accepted ] || fail "notarization of $1 was not accepted: $result"
}

# The app is stapled on its own so it opens offline once copied out of the DMG.
if $notarize; then
  zip="$OUT/notarize.zip"
  ditto -c -k --keepParent "$app" "$zip"
  submit "$zip"
  rm "$zip"
  xcrun stapler staple "$app"
fi

if $dmg; then
  staging=$(mktemp -d)
  trap 'rm -rf "$staging"' EXIT
  ditto "$app" "$staging/$APP_NAME.app"
  ln -s /Applications "$staging/Applications"
  hdiutil create -quiet -volname "$APP_NAME" -srcfolder "$staging" -fs HFS+ -format UDZO -ov "$dmg_file"
  if $sign; then
    codesign --force --timestamp --sign "$identity" "$dmg_file"
  fi
  if $notarize; then
    submit "$dmg_file"
    xcrun stapler staple "$dmg_file"
    spctl --assess --type open --context context:primary-signature --verbose "$dmg_file"
  fi
fi

echo "Built $app ($(du -sh "$app" | cut -f1))$($dmg && echo " and $dmg_file ($(du -h "$dmg_file" | cut -f1))")."
