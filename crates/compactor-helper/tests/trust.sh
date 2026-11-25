#!/usr/bin/env bash
# The trust test: runs the helper as the ordinary user under a private Mach service in the
# per-user launchd domain and shows whom it answers. No root, no admin prompt.
#
#   crates/compactor-helper/tests/trust.sh
#
# Needs a Developer ID Application identity in the keychain (MACOS_SIGN_IDENTITY or the
# first one found). Each probe is a copy of the probe example signed differently. Only the
# signed probe satisfies the app requirement; it must also refuse a helper that isn't signed
# as the helper. Deletes run on a tree in a fresh temp directory only. The job is booted out
# and its plist removed on exit.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

identity=${MACOS_SIGN_IDENTITY:-$(security find-identity -v -p codesigning |
  sed -n 's/^ *[0-9]*) [0-9A-F]* "\(Developer ID Application:.*\)"$/\1/p' | head -n1)}
[ -n "$identity" ] || { echo "trust: no Developer ID Application identity" >&2; exit 1; }

cargo build --locked -p compactor-helper --bin compactor-helper --example probe
target_dir=$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)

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
probe() { "$work/probe-$1" "$label" "${@:2}" || true; }
# `start constrained` adds the spawn constraint of the bundled plist, so launchd only runs a
# helper signed by the team as the helper.
start() {
  local constraint=
  if [ "${1:-}" = constrained ]; then
    constraint="<key>SpawnConstraint</key><dict><key>team-identifier</key><string>3XA3ND2F7P</string><key>signing-identifier</key><string>com.coderscantina.compactor.helper</string></dict>"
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

cp "$target_dir/debug/compactor-helper" "$helper"
codesign --force --timestamp=none --options runtime --identifier com.coderscantina.compactor.helper \
  --sign "$identity" "$helper"
for variant in linker adhoc other signed; do
  cp "$target_dir/debug/examples/probe" "$work/probe-$variant"
done
# `linker` keeps the ad hoc signature the linker gave it.
codesign --force --sign - --identifier com.coderscantina.compactor "$work/probe-adhoc"
codesign --force --timestamp=none --options runtime --identifier com.coderscantina.other \
  --sign "$identity" "$work/probe-other"
codesign --force --timestamp=none --options runtime --identifier com.coderscantina.compactor \
  --sign "$identity" "$work/probe-signed"

mkdir -p "$work/tree/folder/inner"
printf x >"$work/tree/victim"
printf y >"$work/tree/folder/inner/file"

start constrained
expect "linker-signed client" "error unavailable" "$(probe linker read "$work/tree")"
expect "ad hoc client with the app's identifier" "error unavailable" "$(probe adhoc read "$work/tree")"
expect "Developer ID client with another identifier" "error unavailable" "$(probe other read "$work/tree")"
# The client sends twice when the connection drops, so each refused client logs at least once.
refusals=$(grep -c 'refused a caller' "$work/helper.log" || true)
expect "the helper logged the refusals" yes "$([ "$refusals" -ge 3 ] && echo yes || echo "no, $refusals")"
expect "signed client reads" "entries 2" "$(probe signed read "$work/tree")"
expect "signed client deletes a file" deleted "$(probe signed delete "$work/tree/victim")"
expect "signed client deletes a folder" deleted "$(probe signed delete "$work/tree/folder")"
expect "the tree is empty" 0 "$(find "$work/tree" -mindepth 1 | wc -l | tr -d ' ')"
expect "a relative path" "failed 22 Not an absolute path" "$(probe signed delete tree)"
expect "a refused path" "failed 1 Refused: a protected system location" "$(probe signed delete /usr/bin)"

# The helper exits once idle, and launchd starts it again on the next request.
state() { launchctl print "$domain/$label" | sed -n 's/^[[:space:]]*state = //p' | head -n1; }
expect "helper running after a request" running "$(state)"
sleep 12
expect "idle helper not running" "not running" "$(state)"
expect "started again on demand" "entries 0" "$(probe signed read "$work/tree")"

# A helper signed as something else: launchd won't run it under the constraint, and the
# client gives up after its read timeout of 30 seconds.
stop
codesign --force --timestamp=none --options runtime --identifier com.coderscantina.other \
  --sign "$identity" "$helper"
start constrained
expect "helper breaking the spawn constraint" "error unavailable" "$(probe signed read "$work/tree")"
expect "  the kernel stopped it" OS_REASON_CODESIGNING \
  "$(launchctl print "$domain/$label" | sed -n 's/^[[:space:]]*last exit reason = //p' | head -n1)"

# The mirror check on its own, without the constraint: the client refuses a helper not
# signed as the helper.
stop
codesign --force --sign - --identifier com.coderscantina.compactor.helper "$helper"
start
expect "ad hoc helper refused by the client" "error untrusted" "$(probe signed read "$work/tree")"
echo "trust: all checks passed"
