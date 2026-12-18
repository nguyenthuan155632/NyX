//! Descriptor and zombie checks. A test binary of its own: other tests
//! running in parallel would change the descriptor count.

#![cfg(target_os = "macos")]

mod common;

use std::time::{Duration, Instant};

use common::*;
use nyx_pty::{Command, Options, Pty, WindowSize};

#[test]
fn no_descriptor_leaks_and_no_zombies() {
    // Warm up the process-wide reaper (one kqueue, kept for good).
    drop(start(&sh("true")).wait_exit(Duration::from_secs(5)));
    std::thread::sleep(Duration::from_millis(100));
    let before = nyx_pty::open_fd_count();
    let n = iterations() * 5;
    let mut pids = Vec::new();
    let t = Instant::now();
    for i in 0..n {
        match i % 4 {
            // Exits by itself.
            0 => {
                let mut s = start(&sh("echo hi"));
                pids.push(s.pty().pid());
                assert!(s.wait_exit(Duration::from_secs(5)).is_some());
                assert!(s.close(Duration::from_secs(2)));
            }
            // Closed while running.
            1 => {
                let mut s = start(&sh("exec sleep 30"));
                pids.push(s.pty().pid());
                assert!(s.close(Duration::from_secs(2)));
            }
            // Closed mid-flood.
            2 => {
                let mut s = start(&Command::new("/usr/bin/yes"));
                pids.push(s.pty().pid());
                std::thread::sleep(Duration::from_millis(5));
                assert!(s.close(Duration::from_secs(2)));
            }
            // Never attached.
            _ => {
                let pty = Pty::spawn(
                    &sh("echo x; exec sleep 30"),
                    WindowSize::new(80, 24),
                    Options::default(),
                )
                .unwrap();
                pids.push(pty.pid());
                assert!(pty.close(Duration::from_secs(2)));
            }
        }
    }
    for &pid in &pids {
        assert!(
            wait_gone(pid, Duration::from_secs(5)),
            "child {pid} not reaped (zombie or alive)"
        );
    }
    // Shared state (and its kqueue) goes when the last thread lets go.
    let deadline = Instant::now() + Duration::from_secs(2);
    while nyx_pty::open_fd_count() != before && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let after = nyx_pty::open_fd_count();
    eprintln!(
        "{n} spawn/close cycles in {:?}; descriptors {before} -> {after}",
        t.elapsed()
    );
    assert_eq!(before, after, "descriptors leaked");
}
