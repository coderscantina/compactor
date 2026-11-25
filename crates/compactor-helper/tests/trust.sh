#!/usr/bin/env bash
# The trust test: runs the helper as the ordinary user under a private Mach service in the
# per-user launchd domain and shows whom it answers. No root, no admin prompt.
#
#   crates/compactor-helper/tests/trust.sh
#
# Needs a Developer ID Application identity in the keychain (MACOS_SIGN_IDENTITY or the
# first one found). The helper and the probe example are built with the `test-trust` feature,
# under which both sides expect the test identifiers below instead of the production ones.
# Nothing here is ever signed as the real app or helper: a surviving copy can't talk to a
# real helper. Each probe is a copy of the probe example signed differently; only the signed
# probe passes every check. A delete carries an authorization for the delete right, which under
# `test-trust` is `system.burn`, a right anyone gets without a prompt, so nothing asks for a
# password and nothing is written to the authorization database. The real right's prompt needs
# a person. Deletes run on a tree in a fresh temp directory only. The job is
# booted out and every signed file removed on exit, and the end checks that none is left.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

APP_ID=com.coderscantina.compactor.test
HELPER_ID=com.coderscantina.compactor.helper.test
TEAM_ID=3XA3ND2F7P

identity=${MACOS_SIGN_IDENTITY:-$(security find-identity -v -p codesigning |
  sed -n 's/^ *[0-9]*) [0-9A-F]* "\(Developer ID Application:.*\)"$/\1/p' | head -n1)}
[ -n "$identity" ] || { echo "trust: no Developer ID Application identity" >&2; exit 1; }

target_dir=$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)
# The version the helper's floor compares, as bundle.sh writes it.
crate_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
version=$(printf '%s' "$crate_version" | sed -E 's/^([0-9]+\.[0-9]+\.[0-9]+)-([0-9]+)$/\1.\2/')

# The real path: /var is a symlink, and the helper refuses paths through one.
work=$(cd "$(mktemp -d)" && pwd -P)
label=com.coderscantina.compactor.helper.test.$$
domain=gui/$(id -u)
plist=$work/$label.plist
cleanup() {
  launchctl bootout "$domain/$label" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

helper=$work/compactor-helper
signed_files=("$helper")
sign() {
  local file=$1
  shift
  codesign --force --timestamp=none "$@" "$file"
  signed_files+=("$file")
}

cargo build --locked -p compactor-helper --features test-trust --bin compactor-helper
cp "$target_dir/debug/compactor-helper" "$helper"
# A probe with an Info.plist of this bundle version, linked in as a bundle's would be read.
# Each version gets its own file: cargo relinks only when the arguments change.
build_probe() {
  local out=$1 bundle_version=$2 info=$work/Info-$2.plist
  cat >"$info" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$APP_ID</string>
  <key>CFBundleVersion</key><string>$bundle_version</string>
</dict>
</plist>
PLIST
  cargo rustc --locked -q -p compactor-helper --features test-trust --example probe -- \
    -C "link-arg=-Wl,-sectcreate,__TEXT,__info_plist,$info"
  cp "$target_dir/debug/examples/probe" "$out"
}
for variant in linker adhoc other signed unhardened debuggable; do
  build_probe "$work/probe-$variant" "$version"
done
build_probe "$work/probe-old" 26.10.0

sign "$helper" --options runtime --identifier "$HELPER_ID" --sign "$identity"
# `linker` keeps the ad hoc signature the linker gave it.
sign "$work/probe-adhoc" --identifier "$APP_ID" --sign -
sign "$work/probe-other" --options runtime --identifier com.coderscantina.other --sign "$identity"
sign "$work/probe-signed" --options runtime --identifier "$APP_ID" --sign "$identity"
sign "$work/probe-old" --options runtime --identifier "$APP_ID" --sign "$identity"
sign "$work/probe-unhardened" --identifier "$APP_ID" --sign "$identity"
cat >"$work/debuggable.entitlements" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.get-task-allow</key><true/></dict></plist>
PLIST
sign "$work/probe-debuggable" --options runtime --entitlements "$work/debuggable.entitlements" \
  --identifier "$APP_ID" --sign "$identity"

probe() { "$work/probe-$1" "$label" "${@:2}" || true; }
cdhash() { codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p'; }
# `start constrained [cdhash]` adds a spawn constraint as the bundled plist has it, so launchd
# only runs a helper signed by the team as the helper, and with a cdhash only that build.
start() {
  local constraint=
  if [ "${1:-}" = constrained ]; then
    constraint="<key>SpawnConstraint</key><dict><key>team-identifier</key><string>$TEAM_ID</string><key>signing-identifier</key><string>$HELPER_ID</string>"
    # As bundle.sh writes it: one cdhash per architecture, here the build and a made-up one.
    if [ -n "${2:-}" ]; then
      constraint+="<key>cdhash</key><dict><key>\$in</key><array>"
      constraint+="<data>$(xxd -r -p <<<"$2" | base64)</data>"
      constraint+="<data>$(head -c 20 /dev/zero | base64)</data></array></dict>"
    fi
    constraint+="</dict>"
  fi
  cat >"$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array><string>$helper</string><string>--service</string><string>$label</string></array>
  <key>MachServices</key><dict><key>$label</key><true/></dict>
  <key>StandardErrorPath</key><string>$work/helper.log</string>
  $constraint
</dict>
</plist>
PLIST
  launchctl bootstrap "$domain" "$plist"
}
stop() { launchctl bootout "$domain/$label"; }
expect() {
  local name=$1 want=$2 got=$3
  if [ "$got" = "$want" ]; then
    echo "ok    $name: $got"
  else
    echo "FAIL  $name: wanted '$want', got '$got'" >&2
    exit 1
  fi
}
exit_reason() {
  launchctl print "$domain/$label" | sed -n 's/^[[:space:]]*last exit reason = //p' | head -n1
}

mkdir -p "$work/tree/folder/inner"
printf x >"$work/tree/victim"
printf y >"$work/tree/folder/inner/file"

built=$(cdhash "$helper")
start constrained "$built"
expect "linker-signed client" "error unavailable" "$(probe linker read "$work/tree")"
expect "ad hoc client with the app's identifier" "error unavailable" "$(probe adhoc read "$work/tree")"
expect "Developer ID client with another identifier" "error unavailable" "$(probe other read "$work/tree")"
expect "client without the hardened runtime" "error unavailable" "$(probe unhardened read "$work/tree")"
expect "client with get-task-allow" "error unavailable" "$(probe debuggable read "$work/tree")"
expect "client older than the version floor" "error unavailable" "$(probe old read "$work/tree")"
log() { grep -c "refused a caller${1:-}" "$work/helper.log" || true; }
# The client sends twice when the connection drops, so each refused client logs at least once.
expect "the helper logged the refusals" yes "$([ "$(log)" -ge 6 ] && echo yes || echo "no, $(log)")"
expect "  for the hardened runtime" yes "$([ "$(log ': NotHardened')" -ge 1 ] && echo yes || echo no)"
expect "  for the entitlement" yes "$([ "$(log ': Entitlement')" -ge 1 ] && echo yes || echo no)"
expect "  for the version" yes "$([ "$(log ': TooOld')" -ge 1 ] && echo yes || echo no)"
expect "signed client reads" "entries 2" "$(probe signed read "$work/tree")"
expect "signed client deletes a file" deleted "$(probe signed delete "$work/tree/victim")"
expect "signed client deletes a folder" deleted "$(probe signed delete "$work/tree/folder")"
expect "the tree is empty" 0 "$(find "$work/tree" -mindepth 1 | wc -l | tr -d ' ')"
expect "a relative path" "failed 22 Not an absolute path" "$(probe signed delete tree)"
expect "a refused path" "failed 1 Refused: a protected system location" "$(probe signed delete /usr/bin)"
printf z >"$work/tree/kept"
expect "a forged authorization" "error unauthorized" "$(probe signed delete-forged "$work/tree/kept")"
expect "a freed authorization" "error unauthorized" "$(probe signed delete-freed "$work/tree/kept")"
expect "  the file stays" yes "$([ -e "$work/tree/kept" ] && echo yes || echo no)"
expect "  a live authorization deletes it" deleted "$(probe signed delete "$work/tree/kept")"

# The helper exits once idle, and launchd starts it again on the next request.
state() { launchctl print "$domain/$label" | sed -n 's/^[[:space:]]*state = //p' | head -n1; }
expect "helper running after a request" running "$(state)"
sleep 12
expect "idle helper not running" "not running" "$(state)"
expect "started again on demand" "entries 0" "$(probe signed read "$work/tree")"

# Another build signed as the same helper, here with one more code signing flag: the cdhash
# in the constraint stops it, the way it stops an older signed helper copied into the bundle.
# The client gives up after its read timeout of 30 seconds.
stop
sign "$helper" --options runtime,kill --identifier "$HELPER_ID" --sign "$identity"
[ "$(cdhash "$helper")" != "$built" ] || { echo "trust: the cdhash didn't change" >&2; exit 1; }
start constrained "$built"
expect "another build of the helper" "error unavailable" "$(probe signed read "$work/tree")"
expect "  the kernel stopped it" OS_REASON_CODESIGNING "$(exit_reason)"
# The same build runs under the constraint without the cdhash: the cdhash stopped it.
stop
start constrained
expect "  the same build without the cdhash" "entries 0" "$(probe signed read "$work/tree")"

# A helper signed as something else breaks the identifier constraint.
stop
sign "$helper" --options runtime --identifier com.coderscantina.other --sign "$identity"
start constrained
expect "helper breaking the spawn constraint" "error unavailable" "$(probe signed read "$work/tree")"
expect "  the kernel stopped it" OS_REASON_CODESIGNING "$(exit_reason)"

# The mirror check on its own, without the constraint: the client refuses a helper not
# signed as the helper.
stop
sign "$helper" --identifier "$HELPER_ID" --sign -
start
expect "ad hoc helper refused by the client" "error untrusted" "$(probe signed read "$work/tree")"

cleanup
trap - EXIT
left=()
for file in "${signed_files[@]}"; do
  [ -e "$file" ] && left+=("$file")
done
expect "signed files left behind" 0 "${#left[@]}"
expect "launchd job left behind" 0 "$(launchctl list | grep -c "$label" || true)"
echo "trust: all checks passed"
