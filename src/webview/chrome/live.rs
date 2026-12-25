//! The moving picture of a Chrome page: a thread of its own takes the newest
//! frame Chrome drew, makes it ready to show and says that it is there. It
//! never waits for the app, nor the app for it: a frame that is not taken in
//! time is replaced by the next. Nothing is captured while the page is hidden
//! and nobody waits for it to change.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use nyx_sight::coords::Rect;
use nyx_sight::diff::Tolerance;
use nyx_sight::capture::Waker;
use nyx_sight::{Capture, CaptureOptions, Cause, Encoding, Gaps, Image, Moved, ObserveOptions, Observer, Page, Rest};

use super::engine::lock;
use crate::webpictures::{Cover, Wait};

/// Quick to take apart, and hard to tell from the page itself.
const QUALITY: Encoding = Encoding::Jpeg(92);
const FPS: u32 = 60;
/// The time between frames where the page is seen, and where it is not and only
/// somebody waits for it to change: 8 a second, as a WebKit page is looked at.
/// Not evenly then, or what turns at the same pace would stand still.
const SEEN: Gaps = [Duration::from_nanos(1_000_000_000 / FPS as u64); 2];
const UNSEEN: Gaps = [Duration::from_millis(105), Duration::from_millis(135)];
/// How long a still page is waited for before the thread looks up.
const LOOKS: Duration = Duration::from_millis(500);
/// How soon a page whose frames ended is tried again.
const AGAIN: Duration = Duration::from_millis(300);

/// How long the page has to come back to its size before it is asked again, and
/// how often that is done before its pictures are shown as they are.
const FITS: Duration = Duration::from_millis(150);
const TRIES: u32 = 5;
/// Sizes remembered: more than there are pictures under way.
const SIZES: usize = 64;

/// The sizes the page was given and may still come in, in pixels, the newest
/// last. Chrome makes a page as small as its own window, which nobody sees, when
/// its tab comes to the front there: such a picture has a size nobody asked for.
#[derive(Default)]
struct Sizes(VecDeque<(u32, u32)>);

impl Sizes {
    fn ask(&mut self, size: (u32, u32)) {
        if self.0.back() != Some(&size) {
            self.0.push_back(size);
        }
        if self.0.len() > SIZES {
            self.0.pop_front();
        }
    }

    /// Whether a picture this large is one of the page as it was asked for.
    /// Those before that size do not come any more.
    fn fits(&mut self, width: u32, height: u32) -> bool {
        // Chrome rounds where a pixel of the page is not a whole number of them.
        let near = |&(w, h): &(u32, u32)| w.abs_diff(width) <= 3 && h.abs_diff(height) <= 3;
        let at = self.0.iter().rposition(near);
        if let Some(at) = at {
            self.0.drain(..at);
        }
        at.is_some() || self.0.is_empty()
    }
}

/// A picture of the page.
#[derive(Default)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Four bytes for each pixel: blue, green, red and one of no meaning.
    pub pixels: Vec<u8>,
    /// What changed last, in its pixels: told once, and only while asked for.
    pub changed: Vec<Rect<u32>>,
}

#[derive(Default)]
struct Wants {
    page: Option<Page>,
    /// Counts the pages: tells whether it is still the same one.
    pages: u64,
    visible: bool,
    /// Whether what changes is to be told.
    marks: bool,
    sizes: Sizes,
    /// Somebody waits for what is in view to change.
    wait: Option<(u64, Wait)>,
    over: bool,
}

impl Wants {
    /// Whether frames are of use.
    fn looks(&self) -> bool {
        self.visible || self.wait.is_some()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames made ready, and of them those nobody took in time.
    pub frames: u64,
    pub missed: u64,
    /// Frames Chrome sent, also of a page that is not seen.
    pub came: u64,
    /// A capture runs now.
    pub runs: bool,
}

pub struct Live {
    wants: Mutex<Wants>,
    changed: Condvar,
    /// Has the capture that runs look up at once.
    wakes: Mutex<Option<Waker>>,
    ready: Mutex<Option<Picture>>,
    /// A buffer that was shown, for the next picture.
    spare: Mutex<Vec<u8>>,
    stats: Mutex<Stats>,
    wake: Box<dyn Fn() + Send + Sync>,
    moved: Box<dyn Fn(u64, Moved) + Send + Sync>,
    shrunk: Box<dyn Fn() + Send + Sync>,
}

impl Live {
    /// `wake` is called from the thread when there is a new picture and none
    /// was waiting to be taken; `moved` when a wait has what it is for; `shrunk`
    /// when the page has lost its size and is to be given it again.
    pub fn start(
        wake: impl Fn() + Send + Sync + 'static,
        moved: impl Fn(u64, Moved) + Send + Sync + 'static,
        shrunk: impl Fn() + Send + Sync + 'static,
    ) -> std::io::Result<Arc<Live>> {
        let live = Arc::new(Live {
            wants: Mutex::default(),
            changed: Condvar::new(),
            wakes: Mutex::default(),
            ready: Mutex::default(),
            spare: Mutex::default(),
            stats: Mutex::default(),
            wake: Box::new(wake),
            moved: Box::new(moved),
            shrunk: Box::new(shrunk),
        });
        let theirs = live.clone();
        std::thread::Builder::new().name("nyx-chrome-live".into()).spawn(move || theirs.run())?;
        Ok(live)
    }

    fn want(&self, change: impl FnOnce(&mut Wants)) {
        change(&mut lock(&self.wants));
        self.changed.notify_all();
        if let Some(waker) = &*lock(&self.wakes) {
            waker.wake();
        }
    }

    /// The page to show from now on.
    pub fn show(&self, page: Option<Page>) {
        self.want(|w| {
            w.page = page;
            w.pages += 1;
        });
    }

    /// The page is given this size, in pixels. To be told before Chrome is.
    pub fn sized(&self, width: u32, height: u32) {
        lock(&self.wants).sizes.ask((width, height));
    }

    pub fn visible(&self, on: bool) {
        self.want(|w| w.visible = on);
    }

    pub fn marks(&self, on: bool) {
        self.want(|w| w.marks = on);
    }

    /// Whether, and with what tag, the page is watched until it changed and
    /// came to rest.
    pub fn watch(&self, wait: Option<(u64, Wait)>) {
        self.want(|w| w.wait = wait);
    }

    pub fn end(&self) {
        self.want(|w| {
            w.over = true;
            w.page = None;
        });
    }

    /// The newest picture, once.
    pub fn take(&self) -> Option<Picture> {
        lock(&self.ready).take()
    }

    /// `picture` as if the thread had made it.
    #[cfg(test)]
    pub fn hand(&self, picture: Picture) {
        *lock(&self.ready) = Some(picture);
    }

    /// The bytes of a picture that is not shown any more.
    pub fn give_back(&self, pixels: Vec<u8>) {
        *lock(&self.spare) = pixels;
    }

    #[cfg(test)]
    pub fn stats(&self) -> Stats {
        *lock(&self.stats)
    }

    fn run(&self) {
        loop {
            let (page, number) = {
                let idle = |w: &mut Wants| !w.over && !(w.looks() && w.page.is_some());
                let wants = self.changed.wait_while(lock(&self.wants), idle).unwrap_or_else(|e| e.into_inner());
                match &wants.page {
                    Some(page) if !wants.over => (page.clone(), wants.pages),
                    _ => return,
                }
            };
            let _ = self.capture(&page, number);
            *lock(&self.wakes) = None;
            lock(&self.stats).runs = false;
            // Its frames ended: hidden, or lost with the page. A page that is
            // still wanted has some again.
            let wants = lock(&self.wants);
            if wants.looks() && !wants.over && wants.pages == number {
                let _ = self.changed.wait_timeout(wants, AGAIN);
            }
        }
    }

    /// Makes pictures of `page` for as long as it is the one to show.
    fn capture(&self, page: &Page, number: u64) -> nyx_sight::Result<()> {
        let capture = Capture::start(page, CaptureOptions { fps: FPS, encoding: QUALITY, ring: 1 })?;
        *lock(&self.wakes) = Some(capture.waker());
        let before = {
            let mut stats = lock(&self.stats);
            stats.runs = true;
            stats.came
        };
        let mut observer: Option<Observer> = None;
        let (mut file, mut image) = (Vec::new(), Image::default());
        let mut wait = LOOKS;
        let mut gaps = SEEN;
        let mut rest: Option<(u64, Rest, Cover)> = None;
        // Since when the page has a size nobody gave it, and how often it was
        // given its own again.
        let mut shrunk: Option<(Instant, u32)> = None;
        loop {
            let (marks, visible, begins) = {
                let wants = lock(&self.wants);
                if !wants.looks() || wants.over || wants.pages != number {
                    return Ok(());
                }
                let tag = wants.wait.as_ref().map(|(tag, _)| *tag);
                rest.take_if(|(t, ..)| Some(*t) != tag);
                (wants.marks && wants.visible, wants.visible, wants.wait.clone().filter(|_| rest.is_none()))
            };
            let wanted = if visible { SEEN } else { UNSEEN };
            if gaps != wanted {
                gaps = wanted;
                capture.pace(gaps)?;
            }
            if let Some((tag, begins)) = begins {
                rest = Some((tag, begins.begin(Tolerance::LOSSY), begins.cover.clone()));
                capture.refresh()?;
            }
            if !marks {
                observer = None;
            } else if observer.is_none() {
                let options = ObserveOptions { tolerance: Tolerance::LOSSY, ..ObserveOptions::default() };
                observer = Some(Observer::new(options));
                // What changes is told against a picture there is: a page that
                // is still would send none until it changed.
                capture.refresh()?;
            }
            if let Some((at, tries)) = &mut shrunk
                && at.elapsed() >= FITS
                && *tries < TRIES
            {
                (*at, *tries) = (Instant::now(), *tries + 1);
                (self.shrunk)();
                capture.refresh()?;
            }
            if shrunk.is_some() {
                wait = wait.min(FITS);
            }
            let frame = capture.latest(wait)?;
            // Until then nothing newer came. What it takes to go through a
            // large frame is no time in which the page was still.
            let looked = Instant::now();
            lock(&self.stats).came = before + capture.stats().received;
            if let Some((_, rest, cover)) = &mut rest {
                rest.cover(&cover.areas(), Instant::now());
            }
            if let Some(frame) = frame {
                let Ok(geometry) = frame.decode(&mut file, &mut image) else {
                    // A page that is still by now would not send another.
                    capture.refresh()?;
                    continue;
                };
                if lock(&self.wants).sizes.fits(image.width, image.height) {
                    shrunk = None;
                } else {
                    let (_, tries) = *shrunk.get_or_insert_with(|| {
                        (self.shrunk)();
                        (Instant::now(), 1)
                    });
                    if tries < TRIES {
                        wait = LOOKS;
                        continue;
                    }
                }
                if visible {
                    self.put(&image);
                }
                if let Some((tag, rest, _)) = &mut rest
                    && let Some(moved) = rest.push(&image, looked)
                {
                    self.rests(*tag, moved);
                }
                if let Some(observer) = &mut observer {
                    observer.push(&mut image, geometry, frame.document, Instant::now());
                }
            }
            wait = LOOKS;
            if let Some((tag, rest, _)) = &mut rest {
                if let Some(moved) = rest.take(looked) {
                    self.rests(*tag, moved);
                }
                if let Some(at) = rest.due() {
                    wait = at.saturating_duration_since(Instant::now()).min(wait);
                }
            }
            if let Some(observer) = &mut observer {
                if let Some(seen) = observer.take(Instant::now())
                    && matches!(seen.cause, Cause::Change | Cause::StillMoving)
                    && !seen.overview
                {
                    self.point(seen.views.iter().map(|v| v.map.part).collect());
                }
                if let Some(at) = observer.due() {
                    wait = at.saturating_duration_since(Instant::now()).min(wait);
                }
            }
        }
    }

    /// The wait `tag` has what it is for, unless it is over by now.
    fn rests(&self, tag: u64, moved: Moved) {
        if lock(&self.wants).wait.take_if(|(t, _)| *t == tag).is_some() {
            (self.moved)(tag, moved);
        }
    }

    /// `image` is the newest picture.
    fn put(&self, image: &Image) {
        let mut pixels = std::mem::take(&mut *lock(&self.spare));
        pixels.resize(image.width as usize * image.height as usize * 4, 255);
        for (to, from) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(image.rgb.as_chunks::<3>().0) {
            *to = [from[2], from[1], from[0], 255];
        }
        let mut ready = lock(&self.ready);
        let before = ready.replace(Picture { width: image.width, height: image.height, pixels, changed: Vec::new() });
        let mut stats = lock(&self.stats);
        stats.frames += 1;
        stats.missed += u64::from(before.is_some());
        drop((stats, ready));
        match before {
            // What it told of is still to be told.
            Some(before) => {
                if !before.changed.is_empty() {
                    self.point(before.changed);
                }
                self.give_back(before.pixels);
            }
            None => (self.wake)(),
        }
    }

    /// Tells what changed, with the picture that waits or without a new one.
    fn point(&self, changed: Vec<Rect<u32>>) {
        let mut ready = lock(&self.ready);
        match &mut *ready {
            Some(picture) => picture.changed.extend(changed),
            None => {
                *ready = Some(Picture { changed, ..Picture::default() });
                drop(ready);
                (self.wake)();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_of_a_size_nobody_asked_for_does_not_fit() {
        let mut sizes = Sizes::default();
        assert!(sizes.fits(1000, 338), "nothing was asked for");
        sizes.ask((1792, 1442));
        assert!(!sizes.fits(1000, 338));
        assert!(sizes.fits(1792, 1442) && sizes.fits(1790, 1444));

        // One made before the pane was resized is shown until the next comes.
        sizes.ask((1900, 1442));
        sizes.ask((2000, 1442));
        assert!(sizes.fits(1792, 1442) && sizes.fits(1900, 1442));
        assert!(!sizes.fits(1792, 1442), "older than the one that came");
        assert!(sizes.fits(2000, 1442) && !sizes.fits(1900, 1442));

        (0..500).for_each(|n| sizes.ask((n, n)));
        assert_eq!(sizes.0.len(), SIZES);
        assert!(sizes.fits(499, 499));
    }
}
