//! The picker's two kinds of figure: a volume's use and when a folder was scanned.

use std::time::{Duration, SystemTime};

const UNITS: [(f64, &str); 4] = [(1e3, "KB"), (1e6, "MB"), (1e9, "GB"), (1e12, "TB")];

/// `782.1 of 994.7 GB`: both figures in the capacity's unit, as `format::size` would pick it.
pub fn used_of(used: u64, capacity: u64) -> String {
    let (scale, unit) = UNITS
        .iter()
        .rev()
        .find(|(scale, _)| capacity as f64 >= *scale * 0.99995)
        .copied()
        .unwrap_or((1.0, "bytes"));
    let shown = |bytes: u64| bytes as f64 / scale;
    if scale == 1.0 {
        return format!("{used} of {capacity} bytes");
    }
    format!("{:.1} of {:.1} {unit}", shown(used), shown(capacity))
}

/// How long ago `then` was, in the largest whole unit: `just now`, `5 minutes ago`,
/// `yesterday`, `2 days ago`, `3 weeks ago`, `4 months ago`, `2 years ago`.
pub fn ago(then: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(then).unwrap_or(Duration::ZERO).as_secs();
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    match seconds {
        s if s < MINUTE => "just now".into(),
        s if s < HOUR => plural(s / MINUTE, "minute"),
        s if s < DAY => plural(s / HOUR, "hour"),
        s if s < 2 * DAY => "yesterday".into(),
        s if s < 14 * DAY => plural(s / DAY, "day"),
        s if s < 60 * DAY => plural(s / (7 * DAY), "week"),
        s if s < 365 * DAY => plural(s / (30 * DAY), "month"),
        s => plural(s / (365 * DAY), "year"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_use_takes_the_capacity_unit() {
        assert_eq!(
            used_of(782_100_000_000, 994_700_000_000),
            "782.1 of 994.7 GB"
        );
        assert_eq!(used_of(900_000_000, 2_000_000_000_000), "0.0 of 2.0 TB");
        assert_eq!(used_of(2_300_000, 10_500_000), "2.3 of 10.5 MB");
        assert_eq!(used_of(0, 0), "0 of 0 bytes");
    }

    #[test]
    fn scan_times_read_in_the_largest_whole_unit() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let before = |seconds: u64| now - Duration::from_secs(seconds);
        assert_eq!(ago(now + Duration::from_secs(30), now), "just now");
        assert_eq!(ago(before(59), now), "just now");
        assert_eq!(ago(before(60), now), "1 minute ago");
        assert_eq!(ago(before(45 * 60), now), "45 minutes ago");
        assert_eq!(ago(before(3600), now), "1 hour ago");
        assert_eq!(ago(before(23 * 3600), now), "23 hours ago");
        assert_eq!(ago(before(30 * 3600), now), "yesterday");
        assert_eq!(ago(before(2 * 86_400 + 5), now), "2 days ago");
        assert_eq!(ago(before(20 * 86_400), now), "2 weeks ago");
        assert_eq!(ago(before(100 * 86_400), now), "3 months ago");
        assert_eq!(ago(before(800 * 86_400), now), "2 years ago");
    }
}
