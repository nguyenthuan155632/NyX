//! Decides what is worth telling about a page, and when.
//!
//! Each frame is compared with the one before it, which tells what is moving
//! now, and with the pixels last delivered, which tells what the receiver
//! does not know yet. Only the second decides whether something is sent. So
//! a change too slow to notice from one frame to the next adds up until it
//! is, and one that is held back because it keeps moving is still owed: it
//! goes out when it settles, or when its waiting time runs out.
//!
//! The observer has no thread and no clock. The caller gives it frames and
//! the time, and asks at [`due`](Observer::due) for what is ready.

use std::time::{Duration, Instant};

use crate::activity::{Activity, CARET, Hold, MEMORY};
use crate::coords::{Geometry, Rect, ViewMap};
use crate::diff::{Grid, Tolerance, compare};
use crate::error::Result;
use crate::image::Image;
use crate::regions;
use crate::tokens::ImageTokens;

#[derive(Debug, Clone)]
pub struct ObserveOptions {
    /// Side of a tile: 32 or 64 pixels.
    pub tile: u32,
    pub tolerance: Tolerance,
    /// Quiet time after which a change counts as finished.
    pub settle: Duration,
    /// The same for one that is no larger than a text caret. More than the
    /// time a caret shows, and its first blink is no change either.
    pub settle_small: Duration,
    /// The same for a page that has just been opened.
    pub settle_page: Duration,
    /// How long a finished change waits for others still under way, and the
    /// least time between two observations: a list that fills up row by row
    /// is a few of them, not one for each row.
    pub gather: Duration,
    /// Quiet time after which a change right beside something that moves on, such
    /// as the part of a spinner that is there only at times, counts as finished.
    pub settle_beside: Duration,
    /// How long something that never settles is held back at first. Doubles
    /// each time, up to `hold_most`.
    pub hold: Duration,
    pub hold_most: Duration,
    /// After this long, the next change is sent as a whole frame.
    pub resync: Duration,
    /// CSS pixels shown around a change.
    pub padding: u32,
    /// Smallest side of a crop as it is sent; very small images are hard to
    /// read.
    pub least: u32,
    /// Most crops in one observation.
    pub crops: usize,
    /// Longest side of a whole frame as it is sent, and of a crop.
    pub overview_edge: u32,
    pub crop_edge: u32,
}

impl Default for ObserveOptions {
    fn default() -> Self {
        ObserveOptions {
            tile: 32,
            tolerance: Tolerance::EXACT,
            settle: Duration::from_millis(60),
            settle_small: Duration::from_millis(60),
            settle_page: Duration::from_millis(150),
            gather: Duration::from_millis(300),
            settle_beside: Duration::ZERO,
            hold: Duration::from_secs(2),
            hold_most: Duration::from_secs(30),
            resync: Duration::from_secs(60),
            padding: 16,
            least: 200,
            crops: 6,
            overview_edge: 1280,
            crop_edge: 1568,
        }
    }
}

impl ObserveOptions {
    /// How long a tile must rest in which this many samples changed.
    fn settles(&self, samples: u32) -> Duration {
        if samples <= CARET {
            self.settle_small
        } else {
            self.settle
        }
    }
}

/// Why an observation was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The first look at the page.
    First,
    /// Another document was loaded.
    Navigation,
    /// The viewport has another size or scale.
    Resize,
    /// The state was lost; see [`Observer::reset`].
    Lost,
    /// Something changed.
    Change,
    /// Something changed, and it is time for a whole frame again.
    Resync,
    /// Something has been moving for too long to keep waiting for its end.
    StillMoving,
}

/// One image to send.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub image: Image,
    /// The way from the image's pixels to the page.
    pub map: ViewMap,
}

impl View {
    pub fn to_png(&self) -> Result<Vec<u8>> {
        self.image.to_png()
    }
}

/// What changed since the observation before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    /// Counts up by one.
    pub id: u64,
    pub cause: Cause,
    /// The whole frame, reduced; or only the parts that changed.
    pub overview: bool,
    pub views: Vec<View>,
    /// Share of the frame that changed, in percent.
    pub changed: f32,
    /// Parts that differ from what was sent but are still moving, in frame
    /// pixels. They will follow.
    pub moving: Vec<Rect<u32>>,
    pub geometry: Geometry,
    pub taken: Instant,
}

impl Observation {
    /// About how many tokens the images take.
    pub fn tokens(&self, model: &dyn ImageTokens) -> u64 {
        let of = |v: &View| model.estimate(v.image.width, v.image.height);
        self.views.iter().map(of).sum()
    }
}

/// A whole frame that is owed.
struct Fresh {
    cause: Cause,
    since: Instant,
    /// The last change seen while waiting.
    moved: Instant,
}

pub struct Observer {
    options: ObserveOptions,
    grid: Grid,
    document: u64,
    geometry: Geometry,
    current: Image,
    previous: Image,
    delivered: Image,
    fresh: Option<Fresh>,
    /// The last time anything moved at all.
    moved_at: Option<Instant>,
    tiles: Vec<Activity>,
    /// Samples of each tile that changed since the frame before, and that
    /// differ from what was delivered.
    moved: Vec<u32>,
    owed: Vec<u32>,
    /// When each tile will have come to rest, if nothing else changes.
    rest: Vec<Option<Instant>>,
    /// Anything owed at all, wherever on the page it is by now.
    hold: Hold,
    overview_at: Option<Instant>,
    taken_at: Option<Instant>,
    count: u64,
}

impl Observer {
    pub fn new(options: ObserveOptions) -> Observer {
        Observer {
            hold: Hold::new(options.hold),
            options,
            grid: Grid::default(),
            document: 0,
            geometry: Geometry::default(),
            current: Image::default(),
            previous: Image::default(),
            delivered: Image::default(),
            fresh: None,
            moved_at: None,
            tiles: Vec::new(),
            moved: Vec::new(),
            owed: Vec::new(),
            rest: Vec::new(),
            overview_at: None,
            taken_at: None,
            count: 0,
        }
    }

    /// The page as the receiver knows it.
    pub fn delivered(&self) -> &Image {
        &self.delivered
    }

    /// Forgets what was delivered, e.g. after a frame could not be read or
    /// the receiver lost its state: the whole frame is owed again.
    pub fn reset(&mut self, now: Instant) {
        if self.current.width > 0 {
            self.start_over(Cause::Lost, now);
        }
    }

    /// Takes in a frame. `image` gets an old buffer in exchange, to decode
    /// the next frame into. `document` changes when another one was loaded.
    pub fn push(&mut self, image: &mut Image, geometry: Geometry, document: u64, now: Instant) {
        std::mem::swap(&mut self.previous, &mut self.current);
        std::mem::swap(&mut self.current, image);
        let cause = if self.current.bounds() != self.previous.bounds() {
            let first = self.previous.width == 0;
            Some(if first { Cause::First } else { Cause::Resize })
        } else if document != self.document {
            Some(Cause::Navigation)
        } else if geometry.scale != self.geometry.scale || geometry.zoom != self.geometry.zoom {
            Some(Cause::Resize)
        } else {
            None
        };
        self.geometry = geometry;
        self.document = document;
        if let Some(cause) = cause {
            self.start_over(cause, now);
            return;
        }

        let o = &self.options;
        compare(
            &self.current,
            &self.previous,
            &self.grid,
            &o.tolerance,
            &mut self.moved,
        );
        // Of one change over several tiles the edges are no smaller one.
        let mut all = Vec::new();
        if o.settle_small != o.settle {
            all.clone_from(&self.moved);
            let marked: Vec<bool> = self.moved.iter().map(|&m| m > 0).collect();
            for group in regions::connected(&self.grid, &marked) {
                let sum = group.iter().map(|&i| self.moved[i]).sum();
                for i in group {
                    all[i] = sum;
                }
            }
        }
        for (i, &samples) in self.moved.iter().enumerate() {
            if samples > 0 {
                let settle = o.settles(all.get(i).copied().unwrap_or(samples));
                let r = self.grid.rect(i);
                let states = (hash(&self.previous, r), hash(&self.current, r));
                self.tiles[i].changed(now, states, samples, settle, o.hold);
            }
        }
        if self.moved.iter().any(|&m| m > 0) {
            if let Some(fresh) = &mut self.fresh {
                fresh.moved = now;
            }
            // After a long rest, whatever starts to move is new.
            if self.moved_at.is_none_or(|at| now - at > MEMORY) {
                self.hold.renew(o.hold);
            }
            self.moved_at = Some(now);
        }
        if self.fresh.is_some() {
            return;
        }
        self.compare_delivered(now);
    }

    fn start_over(&mut self, cause: Cause, now: Instant) {
        // A page still waiting to be sent keeps the first reason: the receiver
        // knows of no size before this one. It keeps the first deadline too,
        // but for another size, which is drawn anew.
        let (cause, since) = match &self.fresh {
            Some(f) if cause == Cause::Resize => (f.cause, now),
            Some(f) => (f.cause, f.since),
            None => (cause, now),
        };
        self.fresh = Some(Fresh {
            cause,
            since,
            moved: now,
        });
        self.grid = Grid::new(self.current.width, self.current.height, self.options.tile);
        self.tiles.clear();
        self.tiles
            .resize(self.grid.len(), Activity::new(self.options.hold));
        self.owed.clear();
        self.owed.resize(self.grid.len(), 0);
        self.hold = Hold::new(self.options.hold);
    }

    /// Finds what the receiver does not know, and starts or ends the waiting
    /// times that go with it.
    fn compare_delivered(&mut self, now: Instant) {
        let o = &self.options;
        compare(
            &self.current,
            &self.delivered,
            &self.grid,
            &o.tolerance,
            &mut self.owed,
        );
        let mut any = false;
        for (i, tile) in self.tiles.iter_mut().enumerate() {
            if self.owed[i] == 0 {
                tile.hold.since = None;
                continue;
            }
            any = true;
            // Drifted here in steps too small to see: that is a change too.
            if tile.hold.since.is_none() && self.moved.get(i).is_none_or(|&m| m == 0) {
                let r = self.grid.rect(i);
                let states = (hash(&self.delivered, r), hash(&self.current, r));
                tile.changed(now, states, self.owed[i], o.settles(self.owed[i]), o.hold);
            }
            tile.hold.begin(now);
        }
        if any {
            self.hold.begin(now);
        } else {
            self.hold.since = None;
        }
        self.find_rest(now);
    }

    /// Tiles come to rest one by one, but those of one animation together.
    fn find_rest(&mut self, now: Instant) {
        self.rest.clear();
        self.rest.extend(self.tiles.iter().map(Activity::settles));
        let restless: Vec<bool> = self.tiles.iter().map(|t| t.is_restless(now)).collect();
        for group in regions::connected(&self.grid, &restless) {
            let last = group.iter().filter_map(|&i| self.rest[i]).max();
            for i in group {
                self.rest[i] = last;
            }
        }
        let beside = self.options.settle_beside;
        if beside.is_zero() {
            return;
        }
        let moves: Vec<usize> = (0..self.tiles.len()).filter(|&i| self.tiles[i].moves_on(now)).collect();
        for i in 0..self.tiles.len() {
            if self.owed[i] > 0 && moves.iter().any(|&other| other != i && self.grid.touch(i, other)) {
                self.rest[i] = self.rest[i].max(self.tiles[i].last().map(|last| last + beside));
            }
        }
    }

    /// When a tile that is owed may be sent.
    fn ready_at(&self, i: usize) -> Option<Instant> {
        let expires = self.tiles[i].hold.expires()?;
        Some(self.rest[i].map_or(expires, |at| at.min(expires)))
    }

    fn owed_tiles(&self) -> impl Iterator<Item = usize> {
        (0..self.owed.len()).filter(|&i| self.owed[i] > 0)
    }

    /// When [`take`](Self::take) will have something, if no other frame comes
    /// before. `None` when all there is to know has been sent.
    pub fn due(&self) -> Option<Instant> {
        let o = &self.options;
        if let Some(f) = &self.fresh {
            let settle = if f.cause == Cause::Navigation {
                o.settle_page
            } else {
                o.settle
            };
            return Some((f.moved + settle).min(f.since + settle.max(o.hold / 2)));
        }
        let mut first: Option<Instant> = None;
        let mut transitions: Option<Instant> = None;
        for i in self.owed_tiles() {
            let at = self.ready_at(i)?;
            first = Some(first.map_or(at, |f| f.min(at)));
            if self.tiles[i].is_transition() {
                transitions = transitions.max(Some(at));
            }
        }
        let first = first?;
        let due = transitions.map_or(first, |t| t.max(first).min(first + o.gather));
        let due = self.hold.expires().map_or(due, |e| e.min(due));
        Some(self.taken_at.map_or(due, |at| due.max(at + o.gather)))
    }

    /// What is ready to be sent at `now`. From then on it counts as known to
    /// the receiver.
    pub fn take(&mut self, now: Instant) -> Option<Observation> {
        if self.due()? > now {
            return None;
        }
        if let Some(fresh) = self.fresh.take() {
            self.hold = Hold::new(self.options.hold);
            return Some(self.overview(fresh.cause, 100.0, now));
        }
        let all = self.hold.expires().is_some_and(|e| e <= now);
        let mut chosen = vec![false; self.grid.len()];
        let mut settled = false;
        let mut pixels = 0;
        let owed: Vec<usize> = self.owed_tiles().collect();
        for i in owed {
            let ready = self.ready_at(i).is_some_and(|at| at <= now);
            if !ready && !all {
                continue;
            }
            chosen[i] = true;
            pixels += self.grid.rect(i).area();
            let hold = &mut self.tiles[i].hold;
            if self.rest[i].is_some_and(|at| at <= now) {
                settled = true;
                *hold = Hold::new(self.options.hold);
            } else {
                hold.expired(self.options.hold_most);
            }
        }
        if all {
            self.hold.expired(self.options.hold_most);
        }

        let cause = if settled {
            Cause::Change
        } else {
            Cause::StillMoving
        };
        let changed = pixels as f32 * 100.0 / self.current.bounds().area() as f32;
        let old = |at: Instant| now - at >= self.options.resync;
        if self.overview_at.is_none_or(old) {
            return Some(self.overview(Cause::Resync, changed, now));
        }
        let Some(parts) = self.crops(&chosen) else {
            return Some(self.overview(cause, changed, now));
        };
        for part in &parts {
            self.delivered.copy_part(&self.current, *part);
        }
        // Padding may have covered part of a tile that is still owed.
        self.moved.clear();
        self.compare_delivered(now);
        let views = parts.iter().map(|p| self.look(*p)).collect();
        Some(self.observation(cause, false, views, changed, now))
    }

    /// The parts of the frame to send for the chosen tiles, or `None` if the
    /// whole frame, reduced, is no more to send.
    fn crops(&self, chosen: &[bool]) -> Option<Vec<Rect<u32>>> {
        let o = &self.options;
        let frame = self.current.bounds();
        let mut parts = regions::groups(&self.grid, chosen)?;
        let scale = self.geometry.scale.x.max(self.geometry.scale.y).max(1.0);
        let pixels = |css: u32| (css as f64 * scale).ceil() as u32;
        for part in &mut parts {
            *part = regions::pad(*part, pixels(o.padding), pixels(o.least), frame);
        }
        regions::merge(&mut parts, o.crops);
        let sent = |r: Rect<u32>, edge| {
            let (w, h) = self.sent_size(r, edge);
            w as u64 * h as u64
        };
        let total: u64 = parts.iter().map(|&p| sent(p, o.crop_edge)).sum();
        (total < sent(frame, o.overview_edge)).then_some(parts)
    }

    /// The size a part of the frame is sent at: no finer than the page's own
    /// pixels, and with no side longer than `edge`.
    fn sent_size(&self, part: Rect<u32>, edge: u32) -> (u32, u32) {
        let (w, h) = (part.width as f64, part.height as f64);
        let scale = self.geometry.scale;
        let fine = 1f64.min(1.0 / scale.x.max(scale.y));
        let shrink = fine.min(edge as f64 / w.max(h));
        let side = |v: f64| ((v * shrink).round() as u32).max(1);
        (side(w), side(h))
    }

    fn view(&self, part: Rect<u32>, width: u32, height: u32) -> View {
        let image = self.current.crop(part, width, height);
        View {
            map: ViewMap {
                part,
                width: image.width,
                height: image.height,
                geometry: self.geometry,
            },
            image,
        }
    }

    /// A closer look at a part of the newest frame, in frame pixels, without
    /// asking the browser. What was delivered stays as it is.
    pub fn look(&self, part: Rect<u32>) -> View {
        let frame = self.current.bounds();
        let x = part.x.min(frame.width.saturating_sub(1));
        let y = part.y.min(frame.height.saturating_sub(1));
        let part = Rect::new(
            x,
            y,
            part.width.clamp(1, (frame.width - x).max(1)),
            part.height.clamp(1, (frame.height - y).max(1)),
        );
        let (width, height) = self.sent_size(part, self.options.crop_edge);
        self.view(part, width, height)
    }

    fn overview(&mut self, cause: Cause, changed: f32, now: Instant) -> Observation {
        self.delivered.clone_from(&self.current);
        self.overview_at = Some(now);
        self.owed.fill(0);
        for tile in &mut self.tiles {
            tile.hold.since = None;
        }
        self.hold.since = None;
        let frame = self.current.bounds();
        let (width, height) = self.sent_size(frame, self.options.overview_edge);
        let views = vec![self.view(frame, width, height)];
        self.observation(cause, true, views, changed, now)
    }

    fn observation(
        &mut self,
        cause: Cause,
        overview: bool,
        views: Vec<View>,
        changed: f32,
        now: Instant,
    ) -> Observation {
        self.count += 1;
        self.taken_at = Some(now);
        let owed: Vec<bool> = self.owed.iter().map(|&s| s > 0).collect();
        let moving =
            regions::groups(&self.grid, &owed).unwrap_or_else(|| vec![self.current.bounds()]);
        Observation {
            id: self.count,
            cause,
            overview,
            views,
            changed,
            moving,
            geometry: self.geometry,
            taken: now,
        }
    }
}

/// What of a page changed from one picture to another.
#[derive(Debug, Clone, PartialEq)]
pub enum Since {
    Nothing,
    /// These parts of the newer one.
    Parts(Vec<View>),
    /// So much that the whole view, reduced, is no more to send.
    Most,
}

/// Compares two pictures of a page, taken in the same place and size, however
/// long after one another. Pictures of different sizes have `Most` changed.
pub fn since(before: &Image, now: &Image, geometry: Geometry, options: &ObserveOptions) -> Since {
    if before.bounds() != now.bounds() {
        return Since::Most;
    }
    let mut observer = Observer::new(options.clone());
    observer.grid = Grid::new(now.width, now.height, options.tile);
    observer.geometry = geometry;
    let mut owed = Vec::new();
    compare(now, before, &observer.grid, &options.tolerance, &mut owed);
    if owed.iter().all(|&samples| samples == 0) {
        return Since::Nothing;
    }
    observer.current.clone_from(now);
    let chosen: Vec<bool> = owed.iter().map(|&samples| samples > 0).collect();
    match observer.crops(&chosen) {
        Some(parts) => Since::Parts(parts.iter().map(|part| observer.look(*part)).collect()),
        None => Since::Most,
    }
}

/// Tells the states of a tile apart; not meant to resist anyone.
fn hash(image: &Image, r: Rect<u32>) -> u64 {
    const K: u64 = 0x9e37_79b9_7f4a_7c15;
    let mix = |h: u64, v: u64| (h.rotate_left(29) ^ v).wrapping_mul(K);
    let (stride, x) = (image.stride(), r.x as usize * 3);
    // Four at a time, as each step of one has to wait for the step before.
    let mut lanes = [0u64, 1, 2, 3];
    for y in r.y as usize..r.bottom() as usize {
        let row = &image.rgb[y * stride + x..][..r.width as usize * 3];
        let (blocks, rest) = row.as_chunks::<32>();
        for block in blocks {
            for (h, w) in lanes.iter_mut().zip(block.as_chunks::<8>().0) {
                *h = mix(*h, u64::from_le_bytes(*w));
            }
        }
        for &b in rest {
            lanes[0] = mix(lanes[0], b as u64);
        }
    }
    lanes.into_iter().fold(0, mix)
}

#[cfg(test)]
mod tests;
