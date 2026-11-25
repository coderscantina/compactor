# 0010: ask for an admin password before the helper deletes

Status: Adopted by Mike on 2026-11-25, built before 1.0

## Problem

The helper checks which code calls it, never which person. Since the security review it also refuses callers whose user isn't in the group `admin`, so a standard, managed or Guest account gets nothing. That still leaves every admin account on the Mac able to delete as root without a password, once one admin approved the helper. It also leaves a process running as an admin user (any app or script they run, signed or not, as long as it can make the signed app do the work) one step from root deletes: the app's own Apply is the gate, and the app runs without any check that a person is there.

Plain `sudo` and Finder ask for the password for the same act. Compactor shouldn't be the quieter way to remove root-owned files.

## Constraints

- The protocol stays closed: two requests, no new ones. An authorization can travel inside the existing delete request.
- One prompt per Apply, not per item. A basket can hold thousands of items.
- Reading a blocked folder stays prompt-free. It only reads metadata, and a scan can hit hundreds of blocked folders.
- No entitlement or sandbox change. The app and helper stay hardened, without entitlements.

## Choice

- The helper adds a custom right, `com.coderscantina.compactor.delete`, to the authorization database with `AuthorizationRightSet` the first time it runs as root. Its rule is written out instead of naming `authenticate-admin`, which macOS defines as shared with a timeout of 0: a user in the group `admin` with a password, not shared, no timeout and `allow-root` false, so every Apply asks again and the helper's check without interaction still sees the right.
- Before an Apply that holds helper items, the app calls `AuthorizationCreate` and `AuthorizationCopyRights` for that right with `kAuthorizationFlagInteractionAllowed | kAuthorizationFlagExtendRights`. macOS shows its own password or Touch ID sheet. The app turns the result into an `AuthorizationExternalForm` and sends it with the delete request.
- The helper calls `AuthorizationCreateFromExternalForm` and `AuthorizationCopyRights` for the same right without interaction, and refuses the whole delete unless it succeeds. It frees the reference after the request. Read directory doesn't need it.
- The delete request gets the 32-byte external form as a new field, and the protocol version goes up.

## Rejected alternatives

- **Admin group membership only** (built now): stops other accounts, not a process of an admin user, and doesn't show a person is at the keyboard.
- **A prompt per item**: thousands of prompts for one basket.
- **Asking once per app launch** (`shared` rights cached for the session): a process started later in the same session inherits the right, which is the case this decision is about.
- **`SMJobBless` style prompts at registration only**: the approval in login items is once, forever, and is what the review found too weak.

## Consequences

- Every Apply with root-owned items shows one system password prompt. Removing user-owned items doesn't.
- The helper needs `Security.framework`'s authorization calls and a right in the authorization database, which it writes as root on first run. Unregistering should remove the right.
- The trust test can't fully run without a password: the prompt needs a person. The helper's refusal of a missing or forged external form can be tested as the ordinary user.
- The protocol version goes up, so an older helper asks to be registered again.

## Affected contracts

[Helper protocol](../contracts/helper-protocol.md): the delete request gains the authorization, and the trust section the check.
