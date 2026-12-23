//! Capture and observation running on their own, ahead of whoever reads.
//!
//! One thread decodes the newest frame and gives it to the [`Observer`]. What
//! is ready goes into a short queue. When the reader is slow and the queue is
//! full, nothing more is taken from the observer; it keeps adding up what
//! changed, and the reader finds that as one observation later. So the
//! reader never holds up the capture, and never misses a change either.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use crate::capture::{Capture, CaptureOptions, CaptureStats};
use crate::coords::Rect;
use crate::diff::Tolerance;
use crate::error::{Error, Result};
use crate::image::Image;
use crate::observe::{Observation, ObserveOptions, Observer, View};
use crate::page::{Encoding, Page};

/// Observations kept for a slow reader before changes are added up instead.
const QUEUE: usize = 4;
const IDLE: Duration = Duration::from_secs(3600);

/// An observation, with where it came from.
#[derive(Debug, Clone)]
pub struct Sight {
    pub observation: Observation,
    /// The newest frame it includes, and when the browser drew that.
    pub frame: u64,
    pub drawn: SystemTime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WatchStats {
    pub capture: CaptureStats,
    /// Frames decoded and compared.
    pub observed: u64,
    /// Frames that could not be read. The next good one is sent whole.
    pub unreadable: u64,
    /// Time spent decoding and comparing them.
    pub busy: Duration,
}

#[derive(Default)]
struct Queue {
    ready: VecDeque<Sight>,
    stats: WatchStats,
    ended: Option<Error>,
}

struct Shared {
    capture: Capture,
    observer: Mutex<Observer>,
    queue: Mutex<Queue>,
    changed: Condvar,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Watches a page. It ends when this is dropped.
pub struct Watch {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    pub fn start(page: &Page, capture: CaptureOptions, observe: ObserveOptions) -> Result<Watch> {
        let mut observe = observe;
        if matches!(capture.encoding, Encoding::Jpeg(_)) && observe.tolerance == Tolerance::EXACT {
            observe.tolerance = Tolerance::LOSSY;
        }
        // Quiet means a few frames without change, however few there are.
        let frames = Duration::from_secs(2) / capture.fps.clamp(1, 60);
        observe.settle = observe.settle.max(frames);
        let shared = Arc::new(Shared {
            capture: Capture::start(page, capture)?,
            observer: Mutex::new(Observer::new(observe)),
            queue: Mutex::default(),
            changed: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let ours = shared.clone();
        let thread = std::thread::Builder::new()
            .name("nyx-sight-watch".into())
            .spawn(move || {
                if let Err(e) = run(&ours) {
                    lock(&ours.queue).ended = Some(e);
                    ours.changed.notify_all();
                }
            })
            .map_err(|e| Error::Launch(e.to_string()))?;
        Ok(Watch {
            shared,
            thread: Some(thread),
        })
    }

    /// The next observation, or `None` when `timeout` passes and there is
    /// nothing new to know.
    pub fn next(&self, timeout: Duration) -> Result<Option<Sight>> {
        let idle = |q: &mut Queue| q.ready.is_empty() && q.ended.is_none();
        let (mut queue, _) = self
            .shared
            .changed
            .wait_timeout_while(lock(&self.shared.queue), timeout, idle)
            .unwrap_or_else(|e| e.into_inner());
        let was_full = queue.ready.len() == QUEUE;
        match (queue.ready.pop_front(), &queue.ended) {
            (Some(sight), _) => {
                drop(queue);
                if was_full {
                    self.shared.capture.wake();
                }
                Ok(Some(sight))
            }
            (None, Some(why)) => Err(why.clone()),
            (None, None) => Ok(None),
        }
    }

    /// A closer look at a part of the newest frame, in frame pixels.
    pub fn look(&self, part: Rect<u32>) -> View {
        lock(&self.shared.observer).look(part)
    }

    /// Sends the whole page next, for a reader that lost what it had.
    pub fn reset(&self) {
        lock(&self.shared.observer).reset(Instant::now());
        self.shared.capture.wake();
    }

    pub fn stats(&self) -> WatchStats {
        let stats = lock(&self.shared.queue).stats;
        WatchStats {
            capture: self.shared.capture.stats(),
            ..stats
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.capture.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(shared: &Shared) -> Result<()> {
    let (mut file, mut image) = (Vec::new(), Image::default());
    let mut newest = (0, SystemTime::UNIX_EPOCH);
    let mut wait = IDLE;
    while !shared.stop.load(Ordering::SeqCst) {
        let frame = shared.capture.latest(wait)?;
        let start = Instant::now();
        let mut observer = None;
        if let Some(frame) = frame {
            // Decoded before the observer is locked, so that a `look` does
            // not wait for it.
            let decoded = frame.decode(&mut file, &mut image);
            let mut o = lock(&shared.observer);
            match &decoded {
                Ok(geometry) => {
                    o.push(&mut image, *geometry, frame.document, start);
                    newest = (frame.id, frame.drawn);
                }
                Err(_) => {
                    // A page that is still by now would not send another.
                    o.reset(start);
                    shared.capture.refresh()?;
                }
            }
            observer = Some(o);
            let mut queue = lock(&shared.queue);
            queue.stats.observed += u64::from(decoded.is_ok());
            queue.stats.unreadable += u64::from(decoded.is_err());
            queue.stats.busy += start.elapsed();
        }
        let mut observer = observer.unwrap_or_else(|| lock(&shared.observer));
        let room = lock(&shared.queue).ready.len() < QUEUE;
        if room && let Some(observation) = observer.take(Instant::now()) {
            let (frame, drawn) = newest;
            lock(&shared.queue).ready.push_back(Sight {
                observation,
                frame,
                drawn,
            });
            shared.changed.notify_all();
        }
        // With the queue full, the reader wakes this thread when it takes
        // something out.
        wait = match observer.due() {
            Some(at) if lock(&shared.queue).ready.len() < QUEUE => {
                at.saturating_duration_since(Instant::now())
            }
            _ => IDLE,
        };
    }
    Ok(())
}
