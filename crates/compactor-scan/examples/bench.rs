//! Scan benchmark. Prints totals and timings, never file names.
//!
//! ```sh
//! cargo run --release -p compactor-scan --example bench -- <path> [--runs N] [--cancel-ms N] [--rules]
//! ```
//!
//! `--rules` matches the built-in reclaimable rules during the scan and prints the match count and
//! total.
//!
//! Each run is a fresh scan in this process. `--cancel-ms` cancels each run after that many
//! milliseconds and reports how long the cancel took and how many threads were left.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use compactor_scan::{Event, Outcome, RuleSet, Scan, ScanOptions};

fn main() {
    let mut args = std::env::args().skip(1);
    let mut path = None;
    let mut runs = 1;
    let mut cancel_after = None;
    let mut rules = None;
    while let Some(arg) = args.next() {
        let mut number = || args.next().and_then(|n| n.parse::<u64>().ok());
        match arg.as_str() {
            "--runs" => runs = number().expect("--runs N"),
            "--cancel-ms" => {
                cancel_after = Some(Duration::from_millis(number().expect("--cancel-ms N")))
            }
            "--rules" => rules = Some(Arc::new(RuleSet::builtin())),
            _ => path = Some(PathBuf::from(arg)),
        }
    }
    let path = path.expect("usage: bench <path> [--runs N] [--cancel-ms N] [--rules]");
    let baseline = footprint().0;
    let heap_baseline = heap();
    println!(
        "baseline footprint {:.1} MB, {} threads",
        mb(baseline),
        threads()
    );
    for run in 1..=runs {
        let (sender, events) = mpsc::channel();
        let started = Instant::now();
        let options = ScanOptions {
            rules: rules.clone(),
            ..ScanOptions::default()
        };
        let (scan, job) = Scan::start(&path, options, move |event| {
            let _ = sender.send((Instant::now(), event));
        })
        .expect("the path is a readable directory");
        let mut first_event = None;
        let mut first_rows = None;
        let mut cancelled_at = None;
        let mut events_seen = 0;
        let (finished, outcome) = loop {
            let timeout = match (cancel_after, cancelled_at) {
                (Some(after), None) => after.saturating_sub(started.elapsed()),
                _ => Duration::from_secs(3600),
            };
            match events.recv_timeout(timeout) {
                Ok((at, Event::Progress { .. })) => {
                    events_seen += 1;
                    first_event.get_or_insert(at - started);
                    if first_rows.is_none() {
                        let tree = scan.read();
                        if tree.children(tree.root()).next().is_some() {
                            first_rows = Some(at - started);
                        }
                    }
                }
                Ok((at, Event::Done { job: done, outcome })) if done == job => break (at, outcome),
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    scan.cancel();
                    cancelled_at = Some(Instant::now());
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => panic!("the scan stopped reporting"),
            }
        };
        let wall = finished - started;
        let tree = scan.read();
        let root = tree.entry(tree.root()).expect("the root stays");
        let entries = root.items();
        let totals = tree.totals();
        let rate = entries as f64 / wall.as_secs_f64();
        let ms = |d: Option<Duration>| {
            d.map_or("-".into(), |d| format!("{:.1} ms", d.as_secs_f64() * 1e3))
        };
        println!(
            "run {run}: {outcome:?} in {:.3} s, first event {}, first rows {}, {events_seen} progress events",
            wall.as_secs_f64(),
            ms(first_event),
            ms(first_rows),
        );
        println!(
            "  {entries} entries, {:.0} entries/s, disk {} bytes, logical {} bytes, blocked {}",
            rate,
            totals.disk,
            totals.logical,
            tree.blocked_count(),
        );
        if rules.is_some() {
            println!(
                "  {} reclaimable, disk {} bytes",
                tree.reclaimable().count(),
                tree.reclaimable_total().disk,
            );
        }
        if let Some(volume) = tree.volume() {
            println!(
                "  volume used {}, free {}, purgeable {:?}, not accounted for {:?}",
                volume.used,
                volume.free,
                volume.purgeable,
                tree.not_accounted_for(),
            );
        }
        drop(tree);
        if let (Some(at), Outcome::Cancelled) = (cancelled_at, outcome) {
            println!(
                "  cancel took {}, {} threads after Done",
                ms(Some(finished - at)),
                threads(),
            );
        }
        let names = tree_names(&scan);
        let (now, peak) = footprint();
        let per_entry = |bytes: u64| bytes as f64 / entries.max(1) as f64;
        println!(
            "  heap {:.1} bytes per entry, of which names {:.1}; footprint {:.1} MB now, {:.1} MB peak, {:.1} bytes per entry",
            per_entry(heap().saturating_sub(heap_baseline)),
            per_entry(names),
            mb(now),
            mb(peak),
            per_entry(now.saturating_sub(baseline)),
        );
        drop(scan);
    }
    println!("{} threads after the last scan was dropped", threads());
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}

fn task_info() -> libc::proc_taskinfo {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: `info` is a valid out buffer of `size` bytes.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    assert_eq!(written, size, "proc_pidinfo");
    // SAFETY: proc_pidinfo filled the struct.
    unsafe { info.assume_init() }
}

fn threads() -> i32 {
    task_info().pti_threadnum
}

/// Bytes allocated with malloc and not yet freed, whether resident, compressed or swapped.
fn heap() -> u64 {
    let mut stats = std::mem::MaybeUninit::<libc::malloc_statistics_t>::zeroed();
    // SAFETY: a null zone asks for the sum over all zones, `stats` is a valid out pointer.
    unsafe { libc::malloc_zone_statistics(std::ptr::null_mut(), stats.as_mut_ptr()) };
    // SAFETY: malloc_zone_statistics filled the struct.
    unsafe { stats.assume_init() }.size_in_use as u64
}

/// The sum of the name lengths in the tree.
fn tree_names(scan: &Scan) -> u64 {
    let tree = scan.read();
    let mut stack = vec![tree.root()];
    let mut bytes = 0;
    while let Some(id) = stack.pop() {
        bytes += tree.entry(id).map_or(0, |entry| entry.name().len() as u64);
        stack.extend(tree.children(id));
    }
    bytes
}

/// Physical footprint now and at its peak, compressed memory included. Resident size alone
/// undercounts when macOS compresses idle pages.
fn footprint() -> (u64, u64) {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: `info` is a valid out buffer for the v4 flavor.
    let result = unsafe {
        libc::proc_pid_rusage(
            libc::getpid(),
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr().cast(),
        )
    };
    assert_eq!(result, 0, "proc_pid_rusage");
    // SAFETY: proc_pid_rusage filled the struct.
    let info = unsafe { info.assume_init() };
    (info.ri_phys_footprint, info.ri_lifetime_max_phys_footprint)
}
