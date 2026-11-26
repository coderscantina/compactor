//! Numbers as the window shows them. Sizes are decimal, as in Finder: 1 KB is 1,000 bytes.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

const UNITS: [(f64, &str); 4] = [(1e3, "KB"), (1e6, "MB"), (1e9, "GB"), (1e12, "TB")];

/// A size with one decimal, such as `12.3 GB`, or whole bytes under 1 KB.
pub fn size(bytes: u64) -> String {
    if bytes < 1000 {
        return if bytes == 1 {
            "1 byte".into()
        } else {
            format!("{bytes} bytes")
        };
    }
    let value = bytes as f64;
    for (index, (scale, unit)) in UNITS.iter().enumerate() {
        let shown = (value / scale * 10.0).round() / 10.0;
        // 999,960 bytes rounds to 1000.0 KB, which reads better as 1.0 MB.
        if shown < 1000.0 || index == UNITS.len() - 1 {
            return format!("{shown:.1} {unit}");
        }
    }
    unreachable!("the last unit always returns")
}

/// A count with thousands separators, such as `1,001,010`.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `1 item`, `1,234 items`.
pub fn items(n: u64) -> String {
    if n == 1 {
        "1 item".into()
    } else {
        format!("{} items", count(n))
    }
}

/// How long a scan took: `0.4 s`, `12.3 s`, `2 min 5 s`.
pub fn duration(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs_f64();
    if seconds < 60.0 {
        format!("{seconds:.1} s")
    } else {
        let whole = elapsed.as_secs();
        format!("{} min {} s", whole / 60, whole % 60)
    }
}

/// How long ago `time` was, relative to `now`, in the largest whole unit: `today`, `yesterday`,
/// `5 days ago`, `3 weeks ago`, `4 months ago`, `2 years ago`. A time after `now` is `today`.
pub fn age(time: SystemTime, now: SystemTime) -> String {
    const DAY: u64 = 86_400;
    let days = now
        .duration_since(time)
        .map_or(0, |since| since.as_secs() / DAY);
    let (n, unit) = match days {
        0 => return "today".into(),
        1 => return "yesterday".into(),
        2..14 => (days, "day"),
        14..60 => (days / 7, "week"),
        60..730 => (days / 30, "month"),
        _ => (days / 365, "year"),
    };
    format!("{n} {unit}s ago")
}

/// A local date and time such as `25 Nov 2026, 14:03`.
pub fn date(time: SystemTime) -> String {
    let seconds = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs() as libc::time_t,
        Err(before) => -(before.duration().as_secs() as libc::time_t),
    };
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    let mut buffer = [0u8; 64];
    // SAFETY: `tm` is a valid out pointer, filled when localtime_r returns non-null. strftime
    // writes at most `buffer.len()` bytes, NUL included, and returns the length without the NUL.
    let written = unsafe {
        if libc::localtime_r(&seconds, tm.as_mut_ptr()).is_null() {
            return String::new();
        }
        libc::strftime(
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            c"%e %b %Y, %H:%M".as_ptr(),
            tm.as_ptr(),
        )
    };
    String::from_utf8_lossy(&buffer[..written])
        .trim_start()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_take_one_decimal_and_the_largest_fitting_unit() {
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(1000), "1.0 KB");
        assert_eq!(size(4096), "4.1 KB");
        assert_eq!(size(999_949), "999.9 KB");
        assert_eq!(size(999_960), "1.0 MB");
        assert_eq!(size(37_658_624), "37.7 MB");
        assert_eq!(size(782_100_000_000), "782.1 GB");
        assert_eq!(size(2_000_000_000_000), "2.0 TB");
        assert_eq!(size(u64::MAX), "18446744.1 TB");
    }

    #[test]
    fn counts_group_thousands() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(1000), "1,000");
        assert_eq!(count(1_001_010), "1,001,010");
        assert_eq!(items(1), "1 item");
        assert_eq!(items(12_345), "12,345 items");
    }

    #[test]
    fn ages_use_the_largest_whole_unit() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000 * 86_400);
        let ago = |days: u64| age(now - Duration::from_secs(days * 86_400), now);
        assert_eq!(ago(0), "today");
        assert_eq!(ago(1), "yesterday");
        assert_eq!(ago(13), "13 days ago");
        assert_eq!(ago(14), "2 weeks ago");
        assert_eq!(ago(59), "8 weeks ago");
        assert_eq!(ago(60), "2 months ago");
        assert_eq!(ago(729), "24 months ago");
        assert_eq!(ago(730), "2 years ago");
        assert_eq!(age(now + Duration::from_secs(60), now), "today");
    }

    #[test]
    fn durations_switch_to_minutes() {
        assert_eq!(duration(Duration::from_millis(6_740)), "6.7 s");
        assert_eq!(duration(Duration::from_secs(125)), "2 min 5 s");
    }

    #[test]
    fn dates_name_day_month_and_time() {
        let text = date(UNIX_EPOCH + Duration::from_secs(1_800_000_000));
        // 15 Jan 2027 at 08:00 UTC; the hour depends on the machine's time zone.
        assert!(text.ends_with(char::is_numeric), "{text}");
        assert!(text.contains("2027"), "{text}");
        assert!(text.contains("Jan"), "{text}");
    }
}
