# Milestone 09: bundle and signing evidence

Recorded 2026-11-25 on the reference machine (Apple M1 Pro, macOS 27) for version 26.11.0, built from an empty window app.

Command: `CARGO_TARGET_DIR=$HOME/.cache/compactor-target scripts/bundle.sh --sign`

The login keychain held one identity, `Developer ID Application: Michael Wallner (3XA3ND2F7P)`. Signing did not ask for keychain access.

Not run: `--notarize`. Nothing was submitted to Apple, so the bundle has no ticket.

## Verification

```
$ codesign --verify --deep --strict --verbose=2 dist/Compactor.app
dist/Compactor.app: valid on disk
dist/Compactor.app: satisfies its Designated Requirement
exit 0

$ codesign -dv --verbose=4 dist/Compactor.app
Executable=/Users/mwallner/.t3/worktrees/sweeper/t3-3b6ac943-b03827ce01a78d9b/dist/Compactor.app/Contents/MacOS/compactor
Identifier=com.coderscantina.compactor
Format=app bundle with Mach-O thin (arm64)
CodeDirectory v=20500 size=44455 flags=0x10000(runtime) hashes=1378+7 location=embedded
VersionPlatform=1
VersionMin=720896
VersionSDK=1769984
Hash type=sha256 size=32
CandidateCDHash sha256=f5983bf1daa15b566e4c2153b96e8b1cb525e09f
CandidateCDHashFull sha256=f5983bf1daa15b566e4c2153b96e8b1cb525e09f7801ff7b4425c5ca2a2ba1fd
Hash choices=sha256
CMSDigest=f5983bf1daa15b566e4c2153b96e8b1cb525e09f7801ff7b4425c5ca2a2ba1fd
CMSDigestType=2
Executable Segment base=0
Executable Segment limit=13680640
Executable Segment flags=0x1
Page size=16384
CDHash=f5983bf1daa15b566e4c2153b96e8b1cb525e09f
Signature size=9050
Authority=Developer ID Application: Michael Wallner (3XA3ND2F7P)
Authority=Developer ID Certification Authority
Authority=Apple Root CA
Timestamp=25.11.2026 at 14:43:19
Info.plist entries=16
TeamIdentifier=3XA3ND2F7P
Runtime Version=27.2.0
Sealed Resources version=2 rules=13 files=1
Internal requirements count=1 size=188
Total signatures=1
Chosen signature=1

$ codesign -d --entitlements - dist/Compactor.app
Executable=/Users/mwallner/.t3/worktrees/sweeper/t3-3b6ac943-b03827ce01a78d9b/dist/Compactor.app/Contents/MacOS/compactor
[Dict]

$ spctl -a -vv dist/Compactor.app
dist/Compactor.app: accepted
source=Developer ID
origin=Developer ID Application: Michael Wallner (3XA3ND2F7P)
exit 0

$ lipo -archs
arm64

$ plutil -p Info.plist
{
  "CFBundleDevelopmentRegion" => "en"
  "CFBundleDisplayName" => "Compactor"
  "CFBundleDocumentTypes" => [
    0 => {
      "CFBundleTypeName" => "Folder"
      "CFBundleTypeRole" => "Viewer"
      "LSHandlerRank" => "None"
      "LSItemContentTypes" => [
        0 => "public.folder"
      ]
    }
  ]
  "CFBundleExecutable" => "compactor"
  "CFBundleIconFile" => "AppIcon"
  "CFBundleIdentifier" => "com.coderscantina.compactor"
  "CFBundleInfoDictionaryVersion" => "6.0"
  "CFBundleName" => "Compactor"
  "CFBundlePackageType" => "APPL"
  "CFBundleShortVersionString" => "26.11.0"
  "CFBundleVersion" => "26.11.0"
  "LSApplicationCategoryType" => "public.app-category.utilities"
  "LSMinimumSystemVersion" => "14.0"
  "NSHighResolutionCapable" => true
  "NSHumanReadableCopyright" => "MIT License, Coder's Cantina"
  "NSSupportsAutomaticGraphicsSwitching" => true
}
```

`spctl` accepts the bundle as Developer ID on this machine. It is not notarized: on a quarantined download from another Mac Gatekeeper needs the stapled ticket, which only `--notarize` adds. `xcrun stapler validate dist/Compactor.app` is for the notarized build.

## Launch

`open dist/Compactor.app` started `Contents/MacOS/compactor` (pid 57971). System Events listed one window of that process, named `Compactor`. The process was stopped with `kill 57971`.

## Other paths run

- `--universal --sign`: built arm64 and x86_64, `lipo -archs` reports `x86_64 arm64`, `codesign --verify --deep --strict` passes. The bundle is 44 MB against 22 MB for the host build.
- `--dmg`: wrote `dist/Compactor-26.11.0.dmg` (8.6 MB, UDZO) with the app and an `Applications` link.
- Helper embedding, with a copy of the app binary standing in for `compactor-helper` (no real helper exists yet): the binary landed in `Contents/MacOS/compactor-helper`, its plist in `Contents/Library/LaunchDaemons/`, the helper was signed as `com.coderscantina.compactor.helper` with the hardened runtime and the bundle verified. The stand-in was removed and the bundle rebuilt without it.

## Entitlements

None. The app is not sandboxed and the hardened runtime launched it with an empty entitlements file. Shot Studio asks for camera and microphone only, which Compactor does not use. gpui draws with Metal, which needs no exception. Full Disk Access is a user grant in System Settings, not an entitlement.

## Icon

`packaging/macos/AppIcon.svg` is a dark rounded square with four stacked bars that taper, the top one orange. `scripts/app-icon.sh` renders the `.icns` with `rsvg-convert` and `iconutil`. It reads at 1024 px and at 32 px. The taper also resembles a funnel or filter glyph, which Mike may want to weigh against other options.
