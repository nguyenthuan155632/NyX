//! Waits for a page to change and come to rest, once, and says where.
//!
//! Works on frames reduced to the page's own pixels, which is enough to see
//! a change and a quarter of the work on a sharp screen.

use std::time::{Duration, Instant};

use crate::coords::{Geometry, Point, Rect};
use crate::diff::Tolerance;
use crate::image::Image;
use crate::observe::{ObserveOptions, Observer};

/// Quiet time after which a change has come to rest. Longer than an observer
/// that goes on waits: whoever waited acts on it, and is not told again.
const SETTLE: Duration = Duration::from_millis(300);
/// The same for one as small as a caret, which shows for half a second.
const SETTLE_SMALL: Duration = Duration::from_millis(800);
/// How long what rests is held back for what still moves beside it, such as
/// the rest of a panel that opens.
const GATHER: Duration = Duration::from_secs(1);
/// Quiet time beside what goes on moving: longer than most things that turn
/// take to come round.
const BESIDE: Duration = Duration::from_millis(1500);
/// How far around what covers a JPEG frame its pixels are not the page's own:
/// colours are kept for blocks of sixteen, and a frame may be sent as small as
/// it is compared.
const LOSSY_ROOM: f64 = 16.0;
/// Longer than anyone waits.
const NEVER: Duration = Duration::from_secs(48 * 60 * 60);

/// What changed.
#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    /// The parts that did, in pixels of the page from the top left of the
    /// view.
    pub parts: Vec<Rect<f64>>,
    /// They are most of the view.
    pub most: bool,
    /// The view as the one who waited knows it now, for the next
    /// [`Rest::new`]. What still moves is in it as it was before.
    pub known: Image,
}

pub struct Rest {
    observer: Observer,
    /// What it is compared with, until the first frame came.
    from: Option<Image>,
    /// How wide the view is in the page's pixels.
    width: f64,
    tolerance: Tolerance,
    seen: Option<(u32, u32)>,
    /// See [`cover`](Self::cover).
    covered: Vec<Rect<f64>>,
    /// The last frame as it came, while anything is covered.
    raw: Option<Image>,
}

impl Rest {
    /// `from`: the picture that who waits has, or what an earlier wait gave
    /// back; without one, or with one of another size, only what changes from
    /// the first frame on counts. `width`: of the view, in the page's pixels.
    pub fn new(from: Option<Image>, width: f64, tolerance: Tolerance) -> Rest {
        let options = ObserveOptions {
            tolerance,
            settle: SETTLE,
            settle_small: SETTLE_SMALL,
            settle_page: SETTLE,
            gather: GATHER,
            settle_beside: BESIDE,
            hold: NEVER,
            hold_most: NEVER,
            resync: NEVER,
            padding: 0,
            least: 0,
            ..ObserveOptions::default()
        };
        Rest {
            observer: Observer::new(options),
            from,
            width,
            tolerance,
            seen: None,
            covered: Vec::new(),
            raw: None,
        }
    }

    /// Where the frames show something from now on that is not the page's own,
    /// in pixels of the page from the top left of the view: none of that is a
    /// change. What it hides is taken to be as it was known, and compared again
    /// once it is not covered any more.
    pub fn cover(&mut self, areas: &[Rect<f64>], now: Instant) {
        if self.covered == areas {
            return;
        }
        self.covered = areas.to_vec();
        if let Some(mut image) = self.raw.clone() {
            let geometry = self.geometry(&image);
            self.uncover(&mut image);
            self.observer.push(&mut image, geometry, 0, now);
        }
    }

    /// Has `image` show what is known where it is covered.
    fn uncover(&self, image: &mut Image) {
        let known = self.observer.delivered();
        if known.bounds() != image.bounds() {
            return;
        }
        let scale = image.width as f64 / self.width.max(1.0);
        // A change also disturbs the blocks of a JPEG that it is in.
        let room = if self.tolerance == Tolerance::EXACT { 1.0 } else { LOSSY_ROOM };
        let along = |from: f64, long: f64, most: u32| {
            let at = |v: f64| v.clamp(0.0, most as f64) as u32;
            let from_dot = at((from * scale - room).floor());
            (from_dot, at(((from + long) * scale + room).ceil()).saturating_sub(from_dot))
        };
        for area in &self.covered {
            let (x, width) = along(area.x, area.width, image.width);
            let (y, height) = along(area.y, area.height, image.height);
            if width > 0 && height > 0 {
                image.copy_part(known, Rect::new(x, y, width, height));
            }
        }
    }

    fn geometry(&self, image: &Image) -> Geometry {
        let scale = image.width as f64 / self.width.max(1.0);
        Geometry {
            scale: Point::new(scale, scale),
            ..Geometry::default()
        }
    }

    /// How differences are judged.
    pub fn tolerance(&self) -> Tolerance {
        self.tolerance
    }

    /// How many pixels of a frame this wide become one, along each side.
    pub fn sharp(&self, width: u32) -> u32 {
        (width as f64 / self.width.max(1.0)).round().max(1.0) as u32
    }

    /// Takes in a frame. One of another size than those before ends the wait:
    /// all of it changed.
    pub fn push(&mut self, frame: &Image, now: Instant) -> Option<Moved> {
        let mut image = frame.reduced(self.sharp(frame.width));
        self.push_reduced(&mut image, (frame.width, frame.height), now)
    }

    /// The same with a frame of this `size` that is reduced already, by as much
    /// as [`sharp`](Self::sharp) says. `image` gets an old buffer in exchange,
    /// to make the next one in.
    pub fn push_reduced(&mut self, image: &mut Image, size: (u32, u32), now: Instant) -> Option<Moved> {
        let sharp = self.sharp(size.0);
        let geometry = self.geometry(image);
        match self.seen.replace(size) {
            None => {
                let from = self.from.take().and_then(|from| {
                    if from.bounds() == image.bounds() {
                        Some(from)
                    } else if (from.width, from.height) == size {
                        Some(from.reduced(sharp))
                    } else {
                        None
                    }
                });
                let mut from = from.unwrap_or_else(|| image.clone());
                // Known since long ago, so that it is not waited for.
                let long_ago = now.checked_sub(Duration::from_secs(10)).unwrap_or(now);
                self.observer.push(&mut from, geometry, 0, long_ago);
                self.observer.take(long_ago + SETTLE);
            }
            Some(before) if before != size => {
                let height = image.height as f64 / geometry.scale.y;
                return Some(Moved {
                    parts: vec![Rect::new(0.0, 0.0, self.width, height)],
                    most: true,
                    known: std::mem::take(image),
                });
            }
            Some(_) => {}
        }
        self.raw = (!self.covered.is_empty()).then(|| image.clone());
        self.uncover(image);
        self.observer.push(image, geometry, 0, now);
        None
    }

    /// When [`take`](Self::take) will have something, if no other frame comes
    /// before.
    pub fn due(&self) -> Option<Instant> {
        self.observer.due()
    }

    /// What changed and is at rest `now`.
    pub fn take(&mut self, now: Instant) -> Option<Moved> {
        let seen = self.observer.take(now)?;
        let parts = seen.views.iter().map(|v| seen.geometry.rect_to_viewport(v.map.part));
        Some(Moved {
            parts: parts.collect(),
            most: seen.overview,
            known: self.observer.delivered().clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 800;
    const H: u32 = 600;

    /// A view of 400x300 at two dots to a pixel.
    struct Sim {
        rest: Rest,
        screen: Image,
        start: Instant,
        now: Instant,
    }

    fn blank() -> Image {
        Image {
            width: W,
            height: H,
            rgb: vec![250; (W * H * 3) as usize],
        }
    }

    fn fill(image: &mut Image, r: Rect<u32>, shade: u8) {
        let stride = image.stride();
        for y in r.y as usize..r.bottom() as usize {
            image.rgb[y * stride + r.x as usize * 3..][..r.width as usize * 3].fill(shade);
        }
    }

    impl Sim {
        fn new(from: Option<Image>) -> Sim {
            let now = Instant::now();
            Sim {
                rest: Rest::new(from, 400.0, Tolerance::EXACT),
                screen: blank(),
                start: now,
                now,
            }
        }

        /// Ten frames a second for `time` milliseconds, each drawn on by
        /// `draw`; when it ended, and with what.
        fn run(&mut self, time: u64, mut draw: impl FnMut(&mut Image, u64)) -> Option<(u64, Moved)> {
            for t in (0..time).step_by(100) {
                draw(&mut self.screen, t);
                let moved = self.rest.push(&self.screen, self.now).or_else(|| self.rest.take(self.now));
                if let Some(moved) = moved {
                    return Some(((self.now - self.start).as_millis() as u64, moved));
                }
                self.now += Duration::from_millis(100);
            }
            None
        }
    }

    #[test]
    fn a_change_is_told_once_it_rests_and_where_in_the_page() {
        let mut sim = Sim::new(None);
        // It grows for half a second.
        let grown = sim.run(5000, |s, t| {
            if (1000..=1500).contains(&t) {
                fill(s, Rect::new(200, 100, 40 + (t - 1000) as u32 / 5, 60), 20);
            }
        });
        let (at, moved) = grown.expect("a change");
        assert_eq!(at, 1800);
        assert!(!moved.most);
        let [part] = moved.parts[..] else { panic!("{moved:?}") };
        // In pixels of the page, to the tiles around it.
        assert!(part.x <= 100.0 && part.y <= 50.0 && part.x + part.width >= 170.0 && part.width < 130.0, "{part:?}");
    }

    #[test]
    fn a_still_page_a_caret_and_a_spinner_end_no_wait() {
        assert_eq!(Sim::new(None).run(10_000, |_, _| {}), None);
        let caret = |s: &mut Image, t: u64| fill(s, Rect::new(300, 300, 2, 40), if t % 1000 < 500 { 0 } else { 250 });
        assert_eq!(Sim::new(None).run(20_000, caret), None);
        // One that was not there in the picture that was given.
        assert_eq!(Sim::new(Some(blank())).run(20_000, caret), None);
        let spinner = |s: &mut Image, t: u64| {
            fill(s, Rect::new(300, 300, 80, 80), 250);
            fill(s, Rect::new(300 + (t / 100 % 4) as u32 * 20, 300, 20, 80), 30);
        };
        assert_eq!(Sim::new(None).run(20_000, spinner), None);
        // Beside it, what comes to rest is told, and it alone.
        let both = Sim::new(None).run(20_000, |s, t| {
            spinner(s, t);
            if t == 3000 {
                fill(s, Rect::new(20, 500, 200, 40), 90);
            }
        });
        let (at, moved) = both.expect("a change");
        assert_eq!((at, moved.parts.len()), (3300, 1), "{moved:?}");
        // To the tile around it.
        assert!(moved.parts[0].y >= 224.0);
        // The end of the spinner is one as well.
        let ends = Sim::new(None).run(20_000, |s, t| if t < 5000 { spinner(s, t) } else { fill(s, Rect::new(300, 300, 80, 80), 250) });
        // The frame it began with had it at its first place.
        assert!(ends.is_some_and(|(at, _)| (5000..7000).contains(&at)));
    }

    #[test]
    fn what_changed_before_the_wait_is_told_against_what_was_given() {
        let given = blank();
        let mut sim = Sim::new(Some(given));
        fill(&mut sim.screen, Rect::new(20, 20, 100, 40), 0);
        let (at, moved) = sim.run(5000, |_, _| {}).expect("a change");
        assert_eq!((at, moved.parts.len()), (300, 1));
        // And not once more in the next wait.
        let mut next = Sim::new(Some(moved.known));
        next.screen = sim.screen.clone();
        assert_eq!(next.run(3000, |_, _| {}), None);
        // One of another size says nothing.
        let small = given_of(100, 80);
        assert_eq!(Sim::new(Some(small)).run(3000, |_, _| {}), None);
    }

    #[test]
    fn what_covers_the_page_is_no_change_and_hides_none_for_good() {
        // A box over the page, in the page's pixels and in dots.
        let area = Rect::new(100.0, 50.0, 60.0, 40.0);
        let dots = Rect::new(200, 100, 120, 80);
        let covered = |sim: &mut Sim, areas: &[Rect<f64>]| sim.rest.cover(areas, sim.now);

        // It is there from the start and goes: the page is as it was given.
        let mut sim = Sim::new(Some(blank()));
        covered(&mut sim, &[area]);
        fill(&mut sim.screen, dots, 20);
        assert_eq!(sim.run(3000, |_, _| {}), None);
        // The frame without it comes before word of that, or after.
        fill(&mut sim.screen, dots, 250);
        assert_eq!(sim.run(200, |_, _| {}), None);
        covered(&mut sim, &[]);
        assert_eq!(sim.run(3000, |_, _| {}), None);
        let mut sim = Sim::new(Some(blank()));
        covered(&mut sim, &[area]);
        fill(&mut sim.screen, dots, 20);
        assert_eq!(sim.run(1000, |_, _| {}), None);
        covered(&mut sim, &[]);
        assert_eq!(sim.run(200, |_, _| {}), None);
        fill(&mut sim.screen, dots, 250);
        assert_eq!(sim.run(3000, |_, _| {}), None);

        // It moves.
        let mut sim = Sim::new(Some(blank()));
        covered(&mut sim, &[area]);
        fill(&mut sim.screen, dots, 20);
        assert_eq!(sim.run(1000, |_, _| {}), None);
        sim.screen = blank();
        fill(&mut sim.screen, Rect::new(500, 300, 120, 80), 20);
        assert_eq!(sim.run(100, |_, _| {}), None);
        covered(&mut sim, &[Rect::new(250.0, 150.0, 60.0, 40.0)]);
        assert_eq!(sim.run(3000, |_, _| {}), None);

        // What changes beside it is told, and it alone; nothing of the box is
        // in what is known then.
        fill(&mut sim.screen, Rect::new(20, 500, 100, 40), 90);
        let (_, moved) = sim.run(3000, |_, _| {}).expect("a change");
        assert_eq!(moved.parts.len(), 1);
        assert!(moved.parts[0].y >= 224.0 && moved.parts[0].x < 100.0, "{moved:?}");
        let mut clean = blank();
        fill(&mut clean, Rect::new(20, 500, 100, 40), 90);
        assert_eq!(moved.known, clean.reduced(2));

        // What changed under it is told once it is gone, without another frame.
        let mut sim = Sim::new(Some(blank()));
        covered(&mut sim, &[area]);
        fill(&mut sim.screen, dots, 20);
        assert_eq!(sim.run(1000, |_, _| {}), None);
        fill(&mut sim.screen, dots, 120);
        assert_eq!(sim.run(1000, |_, _| {}), None);
        covered(&mut sim, &[]);
        let later = sim.now + Duration::from_secs(1);
        assert_eq!(sim.rest.take(later).map(|moved| moved.parts.len()), Some(1));
    }

    /// A ring of 32 pixels with a quarter of its own colour, turned by `turn`.
    fn ring(s: &mut Image, turn: f64) {
        let own = turn.rem_euclid(1.0) * std::f64::consts::TAU;
        for n in 0..64 * 64 {
            let (x, y) = ((n % 64) as f64 - 31.5, (n / 64) as f64 - 31.5);
            if (22.0..32.0).contains(&x.hypot(y)) {
                let far = (y.atan2(x) - own).rem_euclid(std::f64::consts::TAU);
                let shade = if far < std::f64::consts::FRAC_PI_2 { 90 } else { 221 };
                fill(s, Rect::new(400 + n % 64, 24 + n / 64, 1, 1), shade);
            }
        }
    }

    #[test]
    fn a_ring_ends_no_wait_however_seldom_it_is_seen() {
        // Most of it is in one tile, and the rest in the one below, which is
        // still for more than half of a round.
        for start in 0..20 {
            let mut seed = start;
            let mut sim = Sim::new(None);
            let by = sim.start + Duration::from_secs(8);
            while sim.now < by {
                let t = (sim.now - sim.start).as_millis() as u64 + start * 54;
                ring(&mut sim.screen, (t / 50 * 50) as f64 / 1080.0);
                let moved = sim.rest.push(&sim.screen, sim.now).or_else(|| sim.rest.take(sim.now));
                assert!(moved.is_none(), "{start}: {:?} after {:?}", moved.map(|m| m.parts), sim.now - sim.start);
                // A picture is late at times.
                seed = (seed * 48_271 + 11) % 65_537;
                sim.now += Duration::from_millis([120, 120, 370, 120, 250][seed as usize % 5]);
            }
        }
    }

    fn given_of(width: u32, height: u32) -> Image {
        Image {
            width,
            height,
            rgb: vec![0; (width * height * 3) as usize],
        }
    }

    #[test]
    fn a_new_size_and_a_new_page_are_most_of_the_view() {
        let mut sim = Sim::new(None);
        assert_eq!(sim.run(300, |_, _| {}), None);
        let moved = sim.rest.push(&given_of(600, 600), sim.now).expect("the end");
        assert!(moved.most);
        let mut sim = Sim::new(None);
        let (_, moved) = sim.run(5000, |s, t| if t == 500 { s.rgb.fill(30) }).expect("a change");
        assert!(moved.most);
    }
}
