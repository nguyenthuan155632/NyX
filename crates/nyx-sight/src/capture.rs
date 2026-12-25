//! Continuous capture: a thread that keeps the newest frames of a page.
//!
//! The browser sends a frame whenever the page is drawn anew, one at a time:
//! the next one only after the last was acknowledged. Holding that
//! acknowledgement back sets the pace, and makes the browser skip frames
//! rather than encode ones nobody will look at. It keeps the last frame it
//! skipped and sends it on the acknowledgement, so the final state of a
//! burst always arrives.
//!
//! Frames wait, still encoded, in a small ring. A slow consumer never holds
//! up the thread; it finds the newest frame and a count of those it missed.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::base64;
use crate::cdp::{Event, Events};
use crate::coords::{Geometry, Point};
use crate::error::{Error, Result};
use crate::image::Image;
use crate::pace::{Gaps, Pace};
use crate::page::{Encoding, Page};

#[derive(Debug, Clone, Copy)]
pub struct CaptureOptions {
    /// Most frames in a second, 1 to 60, until [`Capture::pace`] says other.
    pub fps: u32,
    /// PNG by default: it is exact, and decodes faster than JPEG.
    pub encoding: Encoding,
    /// Frames kept for the consumer before the oldest is dropped.
    pub ring: usize,
}

impl Default for CaptureOptions {
    fn default() -> Self {
        CaptureOptions {
            fps: 30,
            encoding: Encoding::Png,
            ring: 4,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    page_scale_factor: f64,
    device_width: f64,
    device_height: f64,
    scroll_offset_x: f64,
    scroll_offset_y: f64,
    timestamp: Option<f64>,
}

#[derive(Deserialize)]
struct Params<'a> {
    data: &'a str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Header {
    metadata: Metadata,
    session_id: u64,
}

/// A captured frame, not decoded yet.
pub struct Frame {
    /// Counts up by one for every frame of a capture.
    pub id: u64,
    /// Counts the documents the page has loaded since the capture began.
    pub document: u64,
    /// When the browser drew it.
    pub drawn: SystemTime,
    /// When it arrived here.
    pub received: Instant,
    metadata: Metadata,
    event: Event,
}

impl Frame {
    /// Decodes into `image`; `file` is scratch space. Both keep their memory
    /// from one frame to the next.
    pub fn decode(&self, file: &mut Vec<u8>, image: &mut Image) -> Result<Geometry> {
        self.read(file)?;
        image.decode(file)?;
        Ok(self.geometry(image))
    }

    /// The encoded image file.
    pub fn read(&self, file: &mut Vec<u8>) -> Result<()> {
        base64::decode(self.event.params::<Params>()?.data.as_bytes(), file)
    }

    /// How this frame, decoded to `image`, lies over the page.
    pub fn geometry(&self, image: &Image) -> Geometry {
        let m = &self.metadata;
        let scale = |pixels: u32, css: f64| if css > 0.0 { pixels as f64 / css } else { 1.0 };
        Geometry {
            scale: Point::new(
                scale(image.width, m.device_width),
                scale(image.height, m.device_height),
            ),
            scroll: Point::new(m.scroll_offset_x, m.scroll_offset_y),
            zoom: if m.page_scale_factor > 0.0 {
                m.page_scale_factor
            } else {
                1.0
            },
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CaptureStats {
    /// The browser has stopped drawing the page: its window is minimized, or
    /// another tab is in front. No frames come until it is back, so silence
    /// says nothing about the page.
    pub hidden: bool,
    pub received: u64,
    /// Frames that were replaced by newer ones before anyone took them.
    pub dropped: u64,
}

struct Asked {
    /// The screencast before it.
    over: u64,
    at: Instant,
    /// How long it is waited for.
    wait: Duration,
}

#[derive(Default)]
struct Ring {
    /// The screencast the last frame was of.
    session: u64,
    /// A new one was asked for, of which there is no frame yet.
    asked: Option<Asked>,
    frames: VecDeque<Frame>,
    stats: CaptureStats,
    /// Set by [`Capture::wake`] until the consumer has seen it.
    woken: bool,
    ended: Option<Error>,
}

struct Shared {
    ring: Mutex<Ring>,
    changed: Condvar,
    pace: Mutex<Pace>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Ring> {
        self.ring.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn pace(&self) -> MutexGuard<'_, Pace> {
        self.pace.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, frame: Frame, keep: usize) {
        let mut ring = self.lock();
        ring.stats.received += 1;
        if ring.frames.len() >= keep {
            ring.frames.pop_front();
            ring.stats.dropped += 1;
        }
        ring.frames.push_back(frame);
        drop(ring);
        self.changed.notify_all();
    }

    fn end(&self, why: Error) {
        self.lock().ended = Some(why);
        self.changed.notify_all();
    }

    /// Waits until there is a frame (true), or `timeout`, or a wake-up.
    fn wait(&self, timeout: Duration) -> Result<(MutexGuard<'_, Ring>, bool)> {
        let idle = |r: &mut Ring| r.frames.is_empty() && !r.woken && r.ended.is_none();
        let (mut ring, _) = self
            .changed
            .wait_timeout_while(self.lock(), timeout, idle)
            .unwrap_or_else(|e| e.into_inner());
        ring.woken = false;
        let any = !ring.frames.is_empty();
        match &ring.ended {
            Some(why) if !any => Err(why.clone()),
            _ => Ok((ring, any)),
        }
    }
}

/// Wakes who waits for a frame of a [`Capture`]; does nothing once that is
/// over.
#[derive(Clone)]
pub struct Waker(Arc<Shared>);

impl Waker {
    pub fn wake(&self) {
        self.0.lock().woken = true;
        self.0.changed.notify_all();
    }
}

/// A running capture. It ends when this is dropped.
pub struct Capture {
    page: Page,
    encoding: Encoding,
    shared: Arc<Shared>,
    cancel: Box<dyn Fn() + Send + Sync>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn start(page: &Page, options: CaptureOptions) -> Result<Capture> {
        let events = page.subscribe(&[
            "Page.screencastFrame",
            "Page.frameNavigated",
            "Page.frameResized",
            "Page.screencastVisibilityChanged",
        ]);
        let cancel = Box::new(events.canceller());
        let gap = Duration::from_secs(1) / options.fps.clamp(1, 60);
        let pace = Mutex::new(Pace::new([gap; 2], Instant::now()));
        let shared = Arc::new(Shared { ring: Mutex::default(), changed: Condvar::new(), pace });
        let thread = {
            let (page, shared) = (page.clone(), shared.clone());
            let params = params(options.encoding);
            let keep = options.ring.max(1);
            std::thread::Builder::new()
                .name("nyx-sight-capture".into())
                .spawn(move || {
                    let ended = run(&page, &params, &events, &shared, keep);
                    shared.end(ended);
                })
                .map_err(|e| Error::Launch(e.to_string()))?
        };
        let capture = Capture {
            page: page.clone(),
            encoding: options.encoding,
            shared,
            cancel,
            thread: Some(thread),
        };
        page.call("Page.startScreencast", params(options.encoding))?;
        Ok(capture)
    }

    /// Asks for a frame even if the page is still.
    pub fn refresh(&self) -> Result<()> {
        restart(&self.page, &params(self.encoding), &self.shared)
    }

    /// Leaves this much time between frames from now on, without a frame
    /// less. A quicker pace begins at once.
    pub fn pace(&self, gaps: Gaps) -> Result<()> {
        self.shared.pace().set(gaps, Instant::now());
        // The thread sleeps until those were due before.
        acknowledge(&self.page, &self.shared)
    }

    /// The newest frame, waiting up to `timeout` for one. Older ones are
    /// dropped and counted.
    pub fn latest(&self, timeout: Duration) -> Result<Option<Frame>> {
        let (mut ring, _) = self.shared.wait(timeout)?;
        let newest = ring.frames.pop_back();
        ring.stats.dropped += ring.frames.len() as u64;
        ring.frames.clear();
        Ok(newest)
    }

    /// The oldest frame still kept, for a consumer that wants every one.
    pub fn next(&self, timeout: Duration) -> Result<Option<Frame>> {
        let (mut ring, _) = self.shared.wait(timeout)?;
        Ok(ring.frames.pop_front())
    }

    /// Makes a waiting [`latest`](Self::latest) return at once.
    pub fn wake(&self) {
        self.waker().wake();
    }

    /// The same for another thread than the one that has the capture.
    pub fn waker(&self) -> Waker {
        Waker(self.shared.clone())
    }

    pub fn stats(&self) -> CaptureStats {
        self.shared.lock().stats
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.page.send("Page.stopScreencast", json!({}));
        (self.cancel)();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn params(encoding: Encoding) -> Value {
    let mut params = encoding.params();
    // Making one takes longer than the time for one where a page is large: the
    // next are begun meanwhile. `Pace` still keeps the pace.
    params["maxFramesInFlight"] = 3.into();
    params["sendLastFrame"] = true.into();
    params
}

/// How long the first frame of a screencast is waited for before another is
/// asked for, and at most after several.
const FIRST: Duration = Duration::from_millis(150);
const LONGEST: Duration = Duration::from_secs(5);

/// Starting a screencast always brings a first frame.
fn restart(page: &Page, params: &Value, shared: &Shared) -> Result<()> {
    {
        let mut ring = shared.lock();
        let wait = ring.asked.as_ref().map_or(FIRST, |a| (a.wait * 2).min(LONGEST));
        ring.asked = Some(Asked { over: ring.session, at: Instant::now(), wait });
    }
    page.send("Page.stopScreencast", json!({}))?;
    page.send("Page.startScreencast", params.clone())
}

/// Tells the browser of the frames that are due that it may send others: one it
/// held back, which is the newest it drew, or else the next it draws.
fn acknowledge(page: &Page, shared: &Shared) -> Result<()> {
    loop {
        let due = shared.pace().due(Instant::now());
        let Some(frame) = due else { return Ok(()) };
        page.send("Page.screencastFrameAck", json!({"sessionId": frame}))?;
    }
}

/// Moves frames from the browser to the ring until the connection or the
/// subscription ends; returns why.
fn run(
    page: &Page,
    params: &Value,
    events: &Events,
    shared: &Shared,
    keep: usize,
) -> Error {
    const IDLE: Duration = Duration::from_secs(3600);
    let mut id = 0;
    let mut document = 0;
    // The screencast of the newest frame, and when that was drawn.
    let mut newest = (0, SystemTime::UNIX_EPOCH);
    loop {
        // Asked for as the page goes to another, it can be lost: the browser says
        // nothing then. A hidden page has none.
        let again = {
            let ring = shared.lock();
            ring.asked.as_ref().filter(|_| !ring.stats.hidden).map(|a| a.at + a.wait)
        };
        if again.is_some_and(|at| at <= Instant::now()) {
            if let Err(e) = restart(page, params, shared) {
                return e;
            }
            continue;
        }
        let next = shared.pace().next().into_iter().chain(again).min();
        let wait = next.map_or(IDLE, |at| at.saturating_duration_since(Instant::now()));
        let event = match events.next(wait) {
            Ok(event) => event,
            Err(e) => return e,
        };
        if let Err(e) = acknowledge(page, shared) {
            return e;
        }
        let Some(event) = event else { continue };
        if event.method == "Page.frameNavigated" {
            document += u64::from(is_main_frame(&event));
            continue;
        }
        if event.method == "Page.screencastVisibilityChanged" {
            #[derive(Deserialize)]
            struct Visibility {
                visible: bool,
            }
            if let Ok(v) = event.params::<Visibility>() {
                shared.lock().stats.hidden = !v.visible;
            }
            continue;
        }
        if event.method == "Page.frameResized" {
            // The browser often sends no frame of the new size by itself.
            if let Err(e) = restart(page, params, shared) {
                return e;
            }
            continue;
        }
        let Ok(header) = event.params::<Header>() else {
            return Error::Bad("a frame without its metadata".into());
        };
        {
            let mut ring = shared.lock();
            ring.session = header.session_id;
            ring.asked.take_if(|a| a.over != header.session_id);
        }
        shared.pace().came(header.session_id, event.received);
        let drawn = header.metadata.timestamp.unwrap_or(0.0).max(0.0);
        let drawn = SystemTime::UNIX_EPOCH + Duration::from_secs_f64(drawn);
        if newest.0 == header.session_id && is_overtaken(drawn, newest.1) {
            continue;
        }
        newest = (header.session_id, drawn);
        id += 1;
        let frame = Frame {
            id,
            document,
            drawn,
            received: event.received,
            metadata: header.metadata,
            event,
        };
        shared.push(frame, keep);
    }
}

/// Whether a frame came after a newer one of its screencast. The browser encodes
/// several at a time, and a light one is done before a heavy one: without this
/// the page could come to rest and be shown as it was just before. By more than
/// a second it is the clock that was set.
fn is_overtaken(drawn: SystemTime, newest: SystemTime) -> bool {
    newest.duration_since(drawn).is_ok_and(|by| !by.is_zero() && by < Duration::from_secs(1))
}

fn is_main_frame(event: &Event) -> bool {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct FrameInfo {
        parent_id: Option<String>,
    }
    #[derive(Deserialize)]
    struct Navigated {
        frame: FrameInfo,
    }
    event
        .params::<Navigated>()
        .is_ok_and(|n| n.frame.parent_id.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_that_a_newer_one_overtook_is_told_from_a_clock_that_was_set() {
        let newest = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        assert!(is_overtaken(newest - Duration::from_millis(16), newest));
        assert!(!is_overtaken(newest, newest) && !is_overtaken(newest + Duration::from_millis(16), newest));
        assert!(!is_overtaken(newest - Duration::from_secs(3600), newest));
    }
}
