//! Cancelling a running scan, in its own test binary so no other test's scan is running.

use std::fs;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use compactor_scan::{Event, Outcome, Scan, ScanOptions};

/// The threads of this process named by the scanner.
fn scanner_threads() -> usize {
    /// Missing from the libc crate.
    const PROC_PIDLISTTHREADS: i32 = 6;
    let mut ids = [0u64; 256];
    // SAFETY: `ids` is a valid out buffer of the given size.
    let bytes = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            PROC_PIDLISTTHREADS,
            0,
            ids.as_mut_ptr().cast(),
            size_of_val(&ids) as i32,
        )
    };
    assert!(bytes > 0, "proc_pidinfo");
    ids[..bytes as usize / 8]
        .iter()
        .filter(|id| {
            let mut info = std::mem::MaybeUninit::<libc::proc_threadinfo>::zeroed();
            let size = size_of::<libc::proc_threadinfo>() as i32;
            // SAFETY: `info` is a valid out buffer of `size` bytes.
            let written = unsafe {
                libc::proc_pidinfo(
                    libc::getpid(),
                    libc::PROC_PIDTHREADINFO,
                    **id,
                    info.as_mut_ptr().cast(),
                    size,
                )
            };
            // SAFETY: zeroed is a valid proc_threadinfo, filled when `written == size`.
            let info = unsafe { info.assume_init() };
            // SAFETY: the kernel NUL terminates the name, and zeroed memory is an empty name.
            let name = unsafe { std::ffi::CStr::from_ptr(info.pth_name.as_ptr()) };
            written == size && name.to_bytes().starts_with(b"compactor-")
        })
        .count()
}

/// Waits up to a second for the scanner's thread count to reach `expected`: the kernel lists a
/// joined thread for a moment after `pthread_join` returns.
fn settles_at(expected: usize) -> usize {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let count = scanner_threads();
        if count == expected || Instant::now() > deadline {
            return count;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// How long `Done` may take to arrive after a cancel.
const CANCEL_BOUND: Duration = Duration::from_secs(3);

#[test]
fn cancel_returns_promptly_and_leaves_no_walker_threads() {
    let dir = tempfile::tempdir().unwrap();
    for top in 0..20 {
        for sub in 0..50 {
            let path = dir.path().join(format!("t{top}/d{sub}"));
            fs::create_dir_all(&path).unwrap();
            for file in 0..10 {
                fs::write(path.join(format!("f{file}")), b"x").unwrap();
            }
        }
    }
    assert_eq!(scanner_threads(), 0);
    let (sender, events) = mpsc::channel();
    let (scan, job) = Scan::start(dir.path(), ScanOptions::default(), move |event| {
        let _ = sender.send((Instant::now(), event));
    })
    .unwrap();
    // Cancel once the first rows are in, while the workers read.
    loop {
        let (_, event) = events.recv().unwrap();
        assert!(matches!(event, Event::Progress { .. }));
        let tree = scan.read();
        if tree.children(tree.root()).next().is_some() {
            break;
        }
    }
    let cancelled = Instant::now();
    scan.cancel();
    let (done, outcome) = loop {
        if let (at, Event::Done { job: done, outcome }) = events.recv().unwrap()
            && done == job
        {
            break (at, outcome);
        }
    };
    assert_eq!(outcome, Outcome::Cancelled);
    // On an idle machine `Done` follows within milliseconds. The bound is loose so a machine busy
    // with other builds doesn't fail it; the outcome above already catches an ignored cancel.
    let took = done - cancelled;
    println!("cancel took {took:?}");
    assert!(took < CANCEL_BOUND, "cancel took {took:?}");
    // The job thread waits for the next job, every walker has been joined.
    assert_eq!(settles_at(1), 1);
    drop(scan);
    assert_eq!(settles_at(0), 0);
}
