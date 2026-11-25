# Security policy

Compactor reads the whole disk, deletes files the user marks, and can install a helper that runs as root. We treat the root helper, the delete paths, the code signature checks between the app and the helper, and the release artifacts as security-sensitive.

## Supported versions

There is no release yet. Once the first release ships, security fixes go to the latest release only. Older releases do not get backported patches, so stay on the latest one.

## Reporting a vulnerability

**Do not open a public GitHub issue for an unpatched vulnerability.**

Report it through one of these channels, in order of preference:

1. **GitHub Security Advisories.** Use the private reporting feature: [submit a security advisory](../../security/advisories/new).
2. **Email.** Write to `security@coderscantina.com` with the subject `Compactor security report`.

Include as much of the following as you can:

- The Compactor version or commit SHA
- macOS version and Mac model
- The affected area, such as the scanner, the basket and delete calls, the root helper, the rules file or the release check
- Reproduction steps or a proof of concept
- What data or access is at risk
- Your CVSS 3.1 estimate, if you have one (optional)

Do not send real file listings from your disk. Describe the layout or build a small test tree that reproduces the problem.

## Response expectations

- Compactor is maintained by a small team, so responses are best effort. We read every report and reply as soon as we can.
- We agree on a disclosure date with you once a fix is ready.
- We credit reporters in the advisory and release notes, if you want credit.

## What counts as a security issue

- Any way to make the root helper read, list or delete something outside its request list, or something it refuses, such as `/System` or the volume root
- A caller that is not the signed Compactor app getting the helper to act for it
- A swapped symlink or path trick that redirects a delete to another location
- Deleting items the user did not mark and apply in the basket
- File names or paths from a scan leaving the machine, or ending up in logs
- Any network request other than the release check, or a release check that sends data about the user or the disk
- Release artifacts that are tampered with, unsigned or not notarized
- Code execution through a crafted `rules.toml` or a crafted directory tree

## What usually does not qualify

- Visual or layout bugs
- Performance problems without a plausible security impact
- Missing features
- Folders the scan cannot read without Full Disk Access or the helper, which is documented behavior
- Data loss caused by a user who marked an item and applied the basket on purpose

If you are not sure, report it privately first. We would rather triage a non-issue than miss a real one.
