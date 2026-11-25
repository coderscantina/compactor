# Milestone 09: release gate evidence

## Update notice

Recorded 2026-11-25 on the reference machine, debug build with `--features control`, version 26.11.0.

Behavior: with `update_check` on and no check in the last 24 hours, the app runs one `/usr/bin/curl` GET of the latest release at startup, after the preferences are read. It saves the check time first (`update_checked`) and the newest tag after a good answer (`latest_release`). A tag that is a newer calendar version than the running one shows "Compactor 26.12.3 is available" with a Download link to the release page, in the picker and in settings, not in scan windows. Any failure is silent. A release build always asks `https://api.github.com/repos/coderscantina/compactor/releases/latest`. Debug and `control` builds read `COMPACTOR_UPDATE_URL`.

Setup: a local Python server on 127.0.0.1:18765 answers every GET with `{"tag_name":"v26.12.3","html_url":"https://github.com/coderscantina/compactor/releases/tag/v26.12.3","draft":false,"prerelease":false}` and logs each request. The app ran with `COMPACTOR_CONTROL=1`, `COMPACTOR_PREFS_DIR` a fresh temp folder and `COMPACTOR_UPDATE_URL` pointing at the server. Screenshots came from the control channel's `picker`, `settings` and `screenshot` requests.

### Check on (empty preferences, so a check is due)

Server access log:

```
2026-11-25T22:38:06 GET /repos/coderscantina/compactor/releases/latest UA Compactor/26.11.0
```

Preferences after the run: `update_check = true`, `update_checked = 1795642686`, `latest_release = 26.12.3`.

Screenshots: `m09/update-notice-on-picker.png`, `m09/update-notice-on-settings.png`.

### Check off (`update_check = false`, a stored `latest_release = 26.12.3`)

Server access log: empty, 0 bytes, with the app open for 5 seconds and both windows shown. Screenshots show no notice even though a newer tag is stored: `m09/update-notice-off-picker.png`, `m09/update-notice-off-settings.png`.

### Check on, checked a minute ago

`update_checked` set to the current time: access log empty, 0 bytes. The gate is once a day.

Screenshots are ignored by git (`docs/evidence/**/*.png`), so they exist only in the worktree's checkout.

### Binary size

Release build, host architecture, `strip -x` on a copy: 18,291,224 bytes before, 18,307,704 bytes after (+16,480 bytes). `serde_json` was already in the tree through gpui, and the request goes through `curl`, so no HTTP client is added. The 20 MB per slice budget is untouched.
