//! Lock fairness, in a test binary of its own: with other tests running in
//! parallel the measurement would include their load.

#![cfg(target_os = "macos")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use nyx_pty::{Command, Options, Pty, Sink, TermLock, WindowSize};

const SECS: fn(u64) -> Duration = Duration::from_secs;

/// A renderer taking the lock every 8 ms during a flood never waits long.
#[test]
fn renderer_is_never_starved() {
    struct Busy(u64);
    impl Sink for Busy {
        fn advance(&mut self, bytes: &[u8]) {
            // Some work per byte, like a parser.
            for &b in bytes {
                self.0 = self.0.rotate_left(5) ^ b as u64;
            }
        }
    }
    let pty = Pty::spawn(
        &Command::new("/usr/bin/yes"),
        WindowSize::new(80, 24),
        Options::default(),
    )
    .unwrap();
    let term = Arc::new(TermLock::new(Busy(0)));
    pty.attach(term.clone(), |_| {}).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let mut worst = Duration::ZERO;
    let mut total = Duration::ZERO;
    let n = 250;
    for _ in 0..n {
        std::thread::sleep(Duration::from_millis(8));
        let t = Instant::now();
        let g = term.lock();
        let waited = t.elapsed();
        // Hold it as a renderer would, briefly.
        std::hint::black_box(g.0);
        std::thread::sleep(Duration::from_micros(500));
        drop(g);
        worst = worst.max(waited);
        total += waited;
    }
    eprintln!("renderer lock wait: worst {worst:?}, mean {:?}", total / n);
    assert!(
        worst < Duration::from_millis(10),
        "renderer waited {worst:?}"
    );
    assert!(pty.close(SECS(2)));
}
