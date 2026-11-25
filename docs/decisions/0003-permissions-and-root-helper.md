# 0003: scan what is readable, offer Full Disk Access, add a root helper on demand

Status: Adopted by Mike on 2026-11-25

## Problem

macOS blocks other apps' containers, Mail, Messages and Safari data without Full Disk Access. Folders owned by root or other users can't be read or removed by the user at all.

## Constraints

- No wall before the first scan shows something.
- A privileged helper is a security surface and needs the Developer ID signature. The certificate is in Mike's keychain.

## Choice

- A scan reads what it can and marks blocked folders with a lock. One hint offers to open the Full Disk Access settings pane.
- A root helper is part of the first release. It is installed on demand through `SMAppService` with one admin prompt, the first time a scan can't read folders that Full Disk Access doesn't cover.
- The helper answers two requests: read a directory's entries, and delete paths the user applied in the basket.
- It can be removed in settings.

## Rejected alternatives

- **No helper**: the agent's recommendation for the first release, repeated in the closing summary, because the helper is the largest and only security-sensitive piece. Mike kept it in.
- **A scan-only helper**: the basket could list things it can't remove.
- **Installing the helper at first launch**: a password dialog before the app has shown anything.
- **Asking for Full Disk Access up front**: a wall before any value.

## Consequences

- The release needs the helper embedded, signed and notarized with the app, and a launchd plist in the bundle.
- The helper's limits are a contract that only Mike loosens.
- Milestone 08 can't be fully verified by an agent: registering the helper asks for an admin password.

## Affected contracts

[Helper protocol](../contracts/helper-protocol.md), [scan model](../contracts/scan-model.md) for blocked directories.
