//! The deletion log: one line per item an Apply removed, moved to the Trash, or failed on, and
//! per item deleted from the Trash afterwards. Off by default; settings switch it on. It lives
//! beside the preferences file as `deletions.log` and is rotated to `deletions.log.old` once it
//! passes 1 MB, so it never takes more than 2 MB.
//!
//! ```text
//! 2026-11-26T14:02:11Z  trashed  1204224  /Users/mike/Downloads/old.dmg
//! 2026-11-26T14:02:12Z  deleted  88001536  /Users/mike/Development/app/node_modules
//! 2026-11-26T14:02:12Z  failed  4096  /Users/mike/Development/app/locked
//! ```
//!
//! Fields are tab-separated (shown as spaces here): the time in UTC, what happened, the size on disk in bytes and the
//! path. A tab, line break or backslash in a path is written as `\t`, `\n` or `\\`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "deletions.log";
/// The size past which the log is rotated before the next write.
const LIMIT: u64 = 1_000_000;

/// What happened to one item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Trashed,
    Deleted,
    /// Deleted from the Trash after an Apply moved it there.
    EmptiedFromTrash,
    Failed,
}

impl Action {
    fn word(self) -> &'static str {
        match self {
            Action::Trashed => "trashed",
            Action::Deleted => "deleted",
            Action::EmptiedFromTrash => "emptied",
            Action::Failed => "failed",
        }
    }
}

/// One line of the log.
pub struct Line<'a> {
    pub action: Action,
    pub size: u64,
    pub path: &'a Path,
}

/// The log file in the preferences folder.
pub fn path() -> PathBuf {
    crate::prefs::dir().join(FILE)
}

/// Appends `lines` to the log in `dir`, rotating it first when it passed the limit.
pub fn append(dir: &Path, lines: &[Line<'_>], now: SystemTime) -> io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let file = dir.join(FILE);
    if std::fs::metadata(&file).is_ok_and(|meta| meta.len() > LIMIT) {
        std::fs::rename(&file, dir.join(format!("{FILE}.old")))?;
    }
    let stamp = timestamp(now);
    let mut text = String::new();
    for line in lines {
        text.push_str(&format!(
            "{stamp}\t{}\t{}\t{}\n",
            line.action.word(),
            line.size,
            escape(&line.path.to_string_lossy())
        ));
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(text.as_bytes())
}

/// Shows the log in Finder. While there is no log yet it says so, and how to get one.
pub fn reveal(cx: &mut gpui::App) {
    let file = path();
    if !file.exists() {
        let detail = if crate::prefs::get(cx).deletion_log {
            "It is written with the next Apply."
        } else {
            "Switch the deletion log on in the settings. It is written with the next Apply."
        };
        crate::tell("There is no deletion log yet", detail, cx);
        return;
    }
    let opened = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&file)
        .status();
    if let Err(error) = opened {
        crate::tell("The deletion log didn't open", &error.to_string(), cx);
    }
}

/// Appends to the log in the preferences folder when the user switched it on. A failure goes
/// to stderr: the log never stops an Apply.
pub fn record(lines: &[Line<'_>], cx: &gpui::App) {
    if !crate::prefs::get(cx).deletion_log {
        return;
    }
    if let Err(error) = append(&crate::prefs::dir(), lines, SystemTime::now()) {
        eprintln!("compactor: write the deletion log: {error}");
    }
}

fn escape(path: &str) -> String {
    path.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
}

/// `2026-11-26T14:02:11Z`.
fn timestamp(time: SystemTime) -> String {
    let secs = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days since 1970 to a civil date, after Howard Hinnant's `civil_from_days`.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn times_are_utc() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let at = UNIX_EPOCH + Duration::from_secs(1_795_701_731);
        assert_eq!(timestamp(at), "2026-11-26T14:02:11Z");
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(timestamp(leap), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn lines_append_and_rotate_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let line = |path| Line {
            action: Action::Trashed,
            size: 4096,
            path,
        };
        append(dir.path(), &[line(Path::new("/a\tb\nc"))], UNIX_EPOCH).unwrap();
        append(dir.path(), &[line(Path::new("/d"))], UNIX_EPOCH).unwrap();
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert_eq!(
            text,
            "1970-01-01T00:00:00Z\ttrashed\t4096\t/a\\tb\\nc\n\
             1970-01-01T00:00:00Z\ttrashed\t4096\t/d\n"
        );

        std::fs::write(dir.path().join(FILE), vec![b'x'; LIMIT as usize + 1]).unwrap();
        append(dir.path(), &[line(Path::new("/e"))], UNIX_EPOCH).unwrap();
        let old = std::fs::metadata(dir.path().join(format!("{FILE}.old"))).unwrap();
        assert_eq!(old.len(), LIMIT + 1);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert_eq!(text, "1970-01-01T00:00:00Z\ttrashed\t4096\t/e\n");
    }
}
