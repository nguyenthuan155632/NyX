//! Back-pressure, in a test binary of its own so that the memory figures
//! are not disturbed by other tests.

#![cfg(target_os = "macos")]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use nyx_pty::{Command, Options, Pty, WindowSize};

const SECS: fn(u64) -> Duration = Duration::from_secs;

/// A slow sink: the child is throttled and memory stays bounded.
#[test]
fn slow_sink_applies_back_pressure() {
    let fed = Arc::new(AtomicUsize::new(0));
    let f = fed.clone();
    let opts = Options {
        buffer: 256 << 10,
        ..Options::default()
    };
    let pty = Pty::spawn(&Command::new("/usr/bin/yes"), WindowSize::new(80, 24), opts).unwrap();
    let rss_before = rss();
    pty.attach_unlocked(
        move |b: &[u8]| {
            f.fetch_add(b.len(), Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(2));
        },
        |_| {},
    )
    .unwrap();
    let mut max_buffered = 0;
    let start = Instant::now();
    while start.elapsed() < SECS(1) {
        max_buffered = max_buffered.max(pty.buffered());
        std::thread::sleep(Duration::from_millis(5));
    }
    let rss_after = rss();
    let fed = fed.load(Ordering::Relaxed);
    eprintln!(
        "fed {fed} bytes in 1 s, max buffered {max_buffered}, rss {} -> {} KiB",
        rss_before / 1024,
        rss_after / 1024
    );
    assert!(max_buffered <= 256 << 10);
    // 16 KiB chunks every 2 ms at most: about 8 MB/s, far below what `yes`
    // could write.
    assert!(fed < 20 << 20, "child was not throttled: {fed}");
    assert!(rss_after < rss_before + (64 << 20), "memory grew");
    assert!(pty.close(SECS(2)));
}

fn rss() -> u64 {
    // SAFETY: all-zero is valid for this plain C struct, which
    // proc_pidinfo fills in.
    unsafe {
        let mut info: libc::proc_taskinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_taskinfo>() as i32;
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        );
        info.pti_resident_size
    }
}
