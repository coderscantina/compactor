//! The update notice. At most once a day, while the `update_check` preference is on, the app asks
//! GitHub for the latest release of `coderscantina/compactor` with one `curl` request. The newest
//! tag it saw is kept in the preferences, so the notice stays up between the daily checks. The
//! picker and the settings window show it as one muted line with a link to the release page.
//!
//! Every failure (offline, rate limit, bad JSON) is silent, and the time of the check is saved
//! before the request, so a failing check isn't retried before tomorrow. Debug builds and builds
//! with the `control` feature read the endpoint from `$COMPACTOR_UPDATE_URL`, for tests against
//! a local server. A release build always asks GitHub.

use std::process::Command;
use std::time::{Duration, SystemTime};

use gpui::{
    App, AppContext, ClickEvent, Div, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::prefs;
use crate::theme::{Palette, TEXT_SM};

pub(crate) const REPO: &str = "https://github.com/coderscantina/compactor";
const LATEST: &str = "https://api.github.com/repos/coderscantina/compactor/releases/latest";
const INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// A release newer than the running app.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Release {
    pub version: String,
    pub url: String,
}

/// The numeric parts of a calendar version or tag: `v26.12.3`, `26.12.3-1` and `26.12.3.1` all
/// read as their numbers. Anything with a non-numeric part is not a version.
fn parts(version: &str) -> Option<Vec<u64>> {
    let version = version.strip_prefix('v').unwrap_or(version);
    version
        .split(['.', '-'])
        .map(|part| part.parse().ok())
        .collect()
}

/// Whether `tag` is a newer version than `current`, compared number by number, so `26.12.3`
/// is newer than `26.9.30`. A missing part counts as 0.
fn is_newer(tag: &str, current: &str) -> bool {
    let (Some(mut tag), Some(mut current)) = (parts(tag), parts(current)) else {
        return false;
    };
    let len = tag.len().max(current.len());
    tag.resize(len, 0);
    current.resize(len, 0);
    tag > current
}

/// Whether a check is due: none yet, a day since the last, or a last one in the future (a clock
/// that was set back).
fn due(last: Option<SystemTime>, now: SystemTime) -> bool {
    last.is_none_or(|last| now.duration_since(last).is_ok_and(|age| age >= INTERVAL) || last > now)
}

/// The `tag_name` of a `releases/latest` answer.
fn tag_of(json: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(json).ok()?;
    let tag = value.get("tag_name")?.as_str()?;
    parts(tag)?;
    Some(tag.strip_prefix('v').unwrap_or(tag).to_owned())
}

fn endpoint() -> String {
    #[cfg(any(debug_assertions, feature = "control"))]
    if let Some(url) = std::env::var("COMPACTOR_UPDATE_URL")
        .ok()
        .filter(|u| !u.is_empty())
    {
        return url;
    }
    LATEST.to_owned()
}

/// One GET with fixed arguments. Only https unless a test endpoint is set.
fn fetch() -> Option<Vec<u8>> {
    let url = endpoint();
    let protocols = if url == LATEST {
        "=https"
    } else {
        "=http,https"
    };
    let output = Command::new("/usr/bin/curl")
        .args([
            "--silent",
            "--fail",
            "--max-time",
            "10",
            "--max-filesize",
            "1000000",
        ])
        .args(["--proto", protocols])
        .args(["--header", "Accept: application/vnd.github+json"])
        .args([
            "--user-agent",
            concat!("Compactor/", env!("CARGO_PKG_VERSION")),
        ])
        .arg(url)
        .output()
        .ok()?;
    output.status.success().then_some(output.stdout)
}

/// Starts the daily check when the preference is on and a day has passed. Call once at startup,
/// after [`prefs::init`].
pub fn start(cx: &mut App) {
    let now = SystemTime::now();
    if !prefs::update_check(cx) || !due(prefs::get(cx).update_checked, now) {
        return;
    }
    prefs::update(cx, |prefs| prefs.update_checked = Some(now));
    cx.spawn(async move |cx| {
        let tag = cx
            .background_spawn(async { fetch().and_then(|json| tag_of(&json)) })
            .await;
        if let Some(tag) = tag {
            cx.update(|cx| prefs::update(cx, |prefs| prefs.latest_release = Some(tag)));
        }
    })
    .detach();
}

/// The newer release the last check found, while the check is on.
pub fn available(cx: &App) -> Option<Release> {
    let prefs = prefs::get(cx);
    let version = prefs.latest_release.as_deref()?;
    (prefs.update_check && is_newer(version, env!("CARGO_PKG_VERSION"))).then(|| Release {
        url: format!("{REPO}/releases/tag/v{version}"),
        version: version.to_owned(),
    })
}

/// The notice as one muted line, or nothing when the app is current.
pub fn notice(palette: &Palette, cx: &App) -> Option<Div> {
    let release = available(cx)?;
    let url = release.url;
    Some(
        div()
            .h(px(28.))
            .flex_none()
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(TEXT_SM)
            .text_color(palette.muted)
            .child(format!("Compactor {} is available", release.version))
            .child(
                div()
                    .id("update-download")
                    .cursor_pointer()
                    .text_color(palette.text)
                    .underline()
                    .hover({
                        let strong = palette.strong;
                        move |style| style.text_color(strong)
                    })
                    .on_click(move |_: &ClickEvent, _, cx| cx.open_url(&url))
                    .child("Download"),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v26.12.3", "26.11.0"));
        assert!(is_newer("v26.12.3", "26.9.30"));
        assert!(is_newer("v26.12.3-1", "26.12.3"));
        assert!(!is_newer("v26.12.3-1", "26.12.3.1"));
        assert!(!is_newer("v26.12.3", "26.12.3-1"));
        assert!(!is_newer("v26.11.0", "26.11.0"));
        assert!(!is_newer("nightly", "26.11.0"));
    }

    #[test]
    fn a_check_is_due_once_a_day() {
        assert!(due(None, at(1_000)));
        assert!(!due(Some(at(1_000)), at(1_000 + 86_399)));
        assert!(due(Some(at(1_000)), at(1_000 + 86_400)));
        assert!(due(Some(at(5_000)), at(1_000)));
    }

    #[test]
    fn the_tag_is_read_from_the_release() {
        assert_eq!(
            tag_of(br#"{"tag_name":"v26.12.3","html_url":"x"}"#).as_deref(),
            Some("26.12.3")
        );
        assert_eq!(tag_of(br#"{"tag_name":"beta"}"#), None);
        assert_eq!(tag_of(b"<html>rate limited"), None);
    }
}
