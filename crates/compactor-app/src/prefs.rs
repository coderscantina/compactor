//! The preferences file: one small `key = value` file in
//! `~/Library/Application Support/com.coderscantina.compactor/`, or in `$COMPACTOR_PREFS_DIR`
//! when that is set, which every manual run and test uses.
//!
//! ```text
//! appearance = system
//! accent = orange
//! size_mode = disk
//! terminal = Terminal
//! update_check = true
//! update_checked = 1764072000
//! latest_release = 26.12.3
//! access_hint = true
//! helper_hint = true
//! deletion_log = false
//! column_widths = 380 160
//! recent = 1764072000 /Users/mike/Development
//! ```
//!
//! A missing or unreadable file gives the defaults, and a line that doesn't parse keeps its
//! default. Saving writes a temporary file and renames it over the old one.
//!
//! In the app, [`init`] loads the file into a global. Read it with [`get`] or the getters
//! ([`terminal_app`], [`update_check`], [`size_mode`]) and change it with [`update`], which saves
//! and redraws every window.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use compactor_scan::SizeMode;
use gpui::{App, Global};

use crate::theme::{AccentPreset, Appearance};

const FILE: &str = "preferences.conf";
/// How many recent folders the file keeps.
pub const RECENTS: usize = 10;

#[derive(Clone, PartialEq, Debug)]
pub struct Prefs {
    pub appearance: Appearance,
    pub accent: AccentPreset,
    /// The size mode a new scan window starts in.
    pub size_mode: SizeMode,
    /// The app "Open in terminal" uses, by name, such as "Terminal" or "Ghostty".
    pub terminal: String,
    /// Whether the app checks once a day for a newer release.
    pub update_check: bool,
    /// When the last check ran, whatever it found.
    pub update_checked: Option<SystemTime>,
    /// The newest release tag the last successful check saw, without the `v`.
    pub latest_release: Option<String>,
    /// Whether a scan with blocked folders offers Full Disk Access.
    pub access_hint: bool,
    /// Whether folders and items only root can reach offer the root helper.
    pub helper_hint: bool,
    /// Whether an Apply writes what it removed to the deletion log, see [`crate::deletion_log`].
    pub deletion_log: bool,
    /// The last width the user set for each column position, in pixels. A new scan window
    /// starts with them, positions past the end use the default.
    pub column_widths: Vec<f32>,
    /// Most recent first, at most [`RECENTS`], one per path.
    pub recents: Vec<Recent>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Recent {
    pub path: PathBuf,
    pub scanned: SystemTime,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            appearance: Appearance::System,
            accent: AccentPreset::Orange,
            size_mode: SizeMode::Disk,
            terminal: "Terminal".into(),
            update_check: true,
            update_checked: None,
            latest_release: None,
            access_hint: true,
            helper_hint: true,
            deletion_log: false,
            column_widths: Vec::new(),
            recents: Vec::new(),
        }
    }
}

impl Prefs {
    /// Reads the file in `dir`. Anything missing or unreadable gives the defaults.
    pub fn load(dir: &Path) -> Prefs {
        std::fs::read_to_string(dir.join(FILE))
            .map(|text| Prefs::parse(&text))
            .unwrap_or_default()
    }

    /// Writes the file into `dir`, creating `dir` if needed, by renaming a complete temporary
    /// file over the old one.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let temporary = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(self.to_text().as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporary, dir.join(FILE))
    }

    pub fn parse(text: &str) -> Prefs {
        let mut prefs = Prefs::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "appearance" => {
                    prefs.appearance = match value {
                        "dark" => Appearance::Dark,
                        "light" => Appearance::Light,
                        _ => Appearance::System,
                    }
                }
                "accent" => {
                    if let Some(accent) = AccentPreset::ALL
                        .into_iter()
                        .find(|accent| accent_name(*accent) == value)
                    {
                        prefs.accent = accent;
                    }
                }
                "size_mode" => {
                    prefs.size_mode = match value {
                        "logical" => SizeMode::Logical,
                        _ => SizeMode::Disk,
                    }
                }
                "terminal" if !value.is_empty() => prefs.terminal = value.to_owned(),
                "update_check" => prefs.update_check = value != "false",
                "update_checked" => {
                    prefs.update_checked = value
                        .parse()
                        .ok()
                        .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds));
                }
                "latest_release" if !value.is_empty() => {
                    prefs.latest_release = Some(value.to_owned())
                }
                "access_hint" => prefs.access_hint = value != "false",
                "helper_hint" => prefs.helper_hint = value != "false",
                "deletion_log" => prefs.deletion_log = value == "true",
                "column_widths" => {
                    prefs.column_widths = value
                        .split_whitespace()
                        .map_while(|width| width.parse::<f32>().ok().filter(|w| w.is_finite()))
                        .collect();
                }
                "recent" if prefs.recents.len() < RECENTS => {
                    let Some((seconds, path)) = value.split_once(' ') else {
                        continue;
                    };
                    let (Ok(seconds), path) = (seconds.parse::<u64>(), PathBuf::from(path)) else {
                        continue;
                    };
                    if path.is_absolute() && prefs.recents.iter().all(|r| r.path != path) {
                        prefs.recents.push(Recent {
                            path,
                            scanned: UNIX_EPOCH + Duration::from_secs(seconds),
                        });
                    }
                }
                _ => {}
            }
        }
        prefs
    }

    pub fn to_text(&self) -> String {
        let appearance = match self.appearance {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        };
        let size_mode = match self.size_mode {
            SizeMode::Disk => "disk",
            SizeMode::Logical => "logical",
        };
        let mut text = format!(
            "appearance = {appearance}\naccent = {}\nsize_mode = {size_mode}\nterminal = {}\n\
             update_check = {}\naccess_hint = {}\nhelper_hint = {}\ndeletion_log = {}\n",
            accent_name(self.accent),
            self.terminal.replace('\n', " ").trim(),
            self.update_check,
            self.access_hint,
            self.helper_hint,
            self.deletion_log,
        );
        if let Some(checked) = self.update_checked {
            let seconds = checked
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            text.push_str(&format!("update_checked = {seconds}\n"));
        }
        if let Some(release) = self.latest_release.as_ref().filter(|r| !r.contains('\n')) {
            text.push_str(&format!("latest_release = {release}\n"));
        }
        if !self.column_widths.is_empty() {
            let widths: Vec<String> = self.column_widths.iter().map(f32::to_string).collect();
            text.push_str(&format!("column_widths = {}\n", widths.join(" ")));
        }
        for recent in &self.recents {
            // A path that isn't UTF-8 or holds a line break can't be written as one line.
            let Some(path) = recent.path.to_str().filter(|path| !path.contains('\n')) else {
                continue;
            };
            let seconds = recent
                .scanned
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_secs());
            text.push_str(&format!("recent = {seconds} {path}\n"));
        }
        text
    }

    /// Puts `path` first in the recent folders, keeping [`RECENTS`].
    pub fn add_recent(&mut self, path: PathBuf, scanned: SystemTime) {
        self.recents.retain(|recent| recent.path != path);
        self.recents.insert(0, Recent { path, scanned });
        self.recents.truncate(RECENTS);
    }

    /// When `path` was last scanned, if it is a recent folder.
    pub fn scanned(&self, path: &Path) -> Option<SystemTime> {
        self.recents
            .iter()
            .find(|recent| recent.path == path)
            .map(|recent| recent.scanned)
    }
}

fn accent_name(accent: AccentPreset) -> &'static str {
    match accent {
        AccentPreset::Orange => "orange",
        AccentPreset::Amber => "amber",
        AccentPreset::Emerald => "emerald",
        AccentPreset::Cyan => "cyan",
    }
}

/// The directory of the preferences file: `$COMPACTOR_PREFS_DIR`, or the app's folder in
/// `~/Library/Application Support`.
pub fn dir() -> PathBuf {
    match std::env::var_os("COMPACTOR_PREFS_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home().join("Library/Application Support/com.coderscantina.compactor"),
    }
}

/// The user's home folder.
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

struct Store {
    dir: PathBuf,
    prefs: Prefs,
}

impl Global for Store {}

/// Loads the preferences from [`dir`]. Call once at startup.
pub fn init(cx: &mut App) {
    let dir = dir();
    let prefs = Prefs::load(&dir);
    cx.set_global(Store { dir, prefs });
}

pub fn get(cx: &App) -> &Prefs {
    &cx.global::<Store>().prefs
}

/// The terminal app's name, for "Open in terminal".
pub fn terminal_app(cx: &App) -> &str {
    &get(cx).terminal
}

/// Whether the daily update check is on.
pub fn update_check(cx: &App) -> bool {
    get(cx).update_check
}

/// The size mode a new scan window starts in.
pub fn size_mode(cx: &App) -> SizeMode {
    get(cx).size_mode
}

/// Changes the preferences, saves them and redraws every window. A failed save is reported on
/// stderr and the change stays for this run.
pub fn update(cx: &mut App, change: impl FnOnce(&mut Prefs)) {
    let store = cx.global_mut::<Store>();
    let before = store.prefs.clone();
    change(&mut store.prefs);
    if store.prefs == before {
        return;
    }
    if let Err(error) = store.prefs.save(&store.dir) {
        eprintln!(
            "compactor: saving preferences in {}: {error}",
            store.dir.display()
        );
    }
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn preferences_survive_a_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut prefs = Prefs {
            appearance: Appearance::Light,
            accent: AccentPreset::Cyan,
            size_mode: SizeMode::Logical,
            terminal: "Ghostty".into(),
            update_check: false,
            update_checked: Some(at(1_700_000_000)),
            latest_release: Some("26.12.3".into()),
            access_hint: false,
            helper_hint: false,
            deletion_log: true,
            column_widths: vec![380., 160.5],
            recents: Vec::new(),
        };
        prefs.add_recent("/Volumes/Backup Disk".into(), at(1_700_000_000));
        prefs.add_recent("/Users/mike/a = b".into(), at(1_800_000_000));
        prefs.save(dir.path()).unwrap();
        assert_eq!(Prefs::load(dir.path()), prefs);
        let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(files.len(), 1, "the temporary file is gone");
    }

    #[test]
    fn a_missing_or_bad_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Prefs::load(dir.path()), Prefs::default());
        std::fs::write(dir.path().join(FILE), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(Prefs::load(dir.path()), Prefs::default());
        let partly = Prefs::parse(
            "accent = purple\nappearance = dark\nterminal =\nupdate_check = maybe\n\
             recent = soon /tmp\nrecent = 5 relative/path\nrecent = 7 /ok\nnonsense\n",
        );
        assert_eq!(partly.accent, AccentPreset::Orange);
        assert_eq!(partly.appearance, Appearance::Dark);
        assert_eq!(partly.terminal, "Terminal");
        assert!(partly.update_check);
        assert_eq!(
            partly.recents,
            [Recent {
                path: "/ok".into(),
                scanned: at(7)
            }]
        );
    }

    #[test]
    fn recents_keep_the_latest_ten_most_recent_first_once_each() {
        let mut prefs = Prefs::default();
        for n in 0..12 {
            prefs.add_recent(format!("/folder/{n}").into(), at(n));
        }
        prefs.add_recent("/folder/5".into(), at(100));
        let paths: Vec<_> = prefs
            .recents
            .iter()
            .map(|recent| recent.path.display().to_string())
            .collect();
        assert_eq!(
            paths,
            [
                "/folder/5",
                "/folder/11",
                "/folder/10",
                "/folder/9",
                "/folder/8",
                "/folder/7",
                "/folder/6",
                "/folder/4",
                "/folder/3",
                "/folder/2"
            ]
        );
        assert_eq!(prefs.scanned(Path::new("/folder/5")), Some(at(100)));
    }
}
