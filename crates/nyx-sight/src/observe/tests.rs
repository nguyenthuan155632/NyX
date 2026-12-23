use super::*;
use crate::coords::Point;

const W: u32 = 480;
const H: u32 = 320;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A page, an observer, and a receiver that knows only what it was sent.
struct Sim {
    observer: Observer,
    screen: Image,
    geometry: Geometry,
    document: u64,
    received: Image,
    start: Instant,
    now: Instant,
    got: Vec<(u64, Observation)>,
}

fn options() -> ObserveOptions {
    // Whole frames at full size, so that the receiver's copy can be compared.
    ObserveOptions {
        overview_edge: 4000,
        crop_edge: 4000,
        least: 32,
        ..ObserveOptions::default()
    }
}

impl Sim {
    fn new(options: ObserveOptions) -> Sim {
        let screen = Image {
            width: W,
            height: H,
            rgb: vec![240; (W * H * 3) as usize],
        };
        let start = Instant::now();
        let mut sim = Sim {
            observer: Observer::new(options),
            received: Image {
                rgb: vec![0; screen.rgb.len()],
                ..screen
            },
            screen,
            geometry: Geometry::default(),
            document: 0,
            start,
            now: start,
            got: Vec::new(),
        };
        sim.push();
        sim.run(500, |_, _| false);
        assert_eq!(sim.causes(), [Cause::First]);
        sim.got.clear();
        sim
    }

    fn push(&mut self) {
        let mut image = self.screen.clone();
        self.observer
            .push(&mut image, self.geometry, self.document, self.now);
    }

    /// Lets `time` pass at 30 frames a second. `draw` gets the milliseconds
    /// since the start of this run and tells whether it drew anything; like
    /// the browser, nothing is captured when it did not.
    fn run(&mut self, time: u64, mut draw: impl FnMut(&mut Image, u64) -> bool) {
        for t in 0..time {
            if t % 33 == 0 && draw(&mut self.screen, t) {
                self.push();
            }
            if self.observer.due().is_some_and(|at| at <= self.now) {
                let o = self.observer.take(self.now).expect("due, so there is one");
                for v in &o.views {
                    let p = v.map.part;
                    if v.image.width < p.width {
                        continue;
                    }
                    for y in 0..p.height as usize {
                        let len = p.width as usize * 3;
                        let to = ((p.y as usize + y) * W as usize + p.x as usize) * 3;
                        self.received.rgb[to..to + len]
                            .copy_from_slice(&v.image.rgb[y * len..][..len]);
                    }
                }
                let at = self.now - self.start;
                self.got.push((at.as_millis() as u64, o));
            } else {
                assert!(self.observer.take(self.now).is_none());
            }
            self.now += ms(1);
        }
    }

    fn still(&mut self, time: u64) {
        self.run(time, |_, _| false);
    }

    fn once(&mut self, r: Rect<u32>, color: u8) {
        paint(&mut self.screen, r, color);
        self.push();
    }

    fn causes(&self) -> Vec<Cause> {
        self.got.iter().map(|(_, o)| o.cause).collect()
    }

    /// Whether the receiver knows what the page looks like.
    fn assert_in_step(&self) {
        let mut changed = Vec::new();
        let grid = Grid::new(W, H, 32);
        compare(
            &self.screen,
            &self.received,
            &grid,
            &Tolerance::EXACT,
            &mut changed,
        );
        assert!(changed.iter().all(|&c| c == 0), "the receiver is behind");
    }

    fn pixels_sent(&self) -> u64 {
        let views = self.got.iter().flat_map(|(_, o)| &o.views);
        views.map(|v| v.image.bounds().area()).sum()
    }
}

fn paint(image: &mut Image, r: Rect<u32>, color: u8) {
    let stride = image.stride();
    for y in r.y..r.bottom() {
        let at = y as usize * stride + r.x as usize * 3;
        image.rgb[at..at + r.width as usize * 3].fill(color);
    }
}

/// A bar that turns, more or less: different at every frame.
fn spinner(image: &mut Image, r: Rect<u32>, t: u64) {
    paint(image, r, 240);
    let x = r.x + (t / 33 * 7 % (r.width as u64 - 6)) as u32;
    // The shade makes a lap differ from the ones before it.
    let shade = (t / 33 % 101) as u8;
    paint(image, Rect::new(x, r.y, 6, r.height), shade);
}

const SPINNER: Rect<u32> = Rect::new(400, 40, 32, 32);

#[test]
fn a_still_page_sends_nothing() {
    let mut sim = Sim::new(options());
    // Drawn again and again without a change.
    sim.run(200_000, |_, _| true);
    assert!(sim.got.is_empty());
    assert_eq!(sim.observer.due(), None);
}

#[test]
fn a_small_change_is_one_small_crop_soon() {
    let mut sim = Sim::new(options());
    let at = (sim.now - sim.start).as_millis() as u64;
    sim.once(Rect::new(100, 100, 40, 12), 0);
    sim.still(3000);
    assert_eq!(sim.got.len(), 1);
    let (when, o) = &sim.got[0];
    assert!(when - at <= 61, "after {} ms", when - at);
    assert!(!o.overview && o.views.len() == 1 && o.moving.is_empty());
    assert!(o.views[0].map.part.contains(&Rect::new(100, 100, 40, 12)));
    assert!(o.views[0].image.bounds().area() < 128 * 128);
    assert!(o.changed > 0.0 && o.changed < 3.0);
    sim.assert_in_step();
}

#[test]
fn far_changes_are_separate_crops_and_near_ones_are_joined() {
    let mut sim = Sim::new(options());
    paint(&mut sim.screen, Rect::new(0, 0, 10, 10), 0);
    paint(&mut sim.screen, Rect::new(70, 0, 10, 10), 0);
    sim.once(Rect::new(460, 300, 10, 10), 0);
    sim.still(1000);
    assert_eq!(sim.got.len(), 1);
    assert_eq!(sim.got[0].1.views.len(), 2);
    sim.assert_in_step();
}

#[test]
fn a_large_change_is_a_reduced_overview() {
    let mut sim = Sim::new(ObserveOptions {
        overview_edge: 240,
        ..ObserveOptions::default()
    });
    paint(&mut sim.screen, Rect::new(0, 0, W, H - 40), 90);
    sim.push();
    sim.now += ms(300);
    let o = sim.observer.take(sim.now).unwrap();
    assert!(o.overview && o.cause == Cause::Change);
    assert_eq!(
        (o.views[0].image.width, o.views[0].image.height),
        (240, 160)
    );
    assert_eq!(o.views[0].map.click(0, 0), Point::new(1.0, 1.0));
    // And a closer look at any part of it is there for the asking.
    let close = sim.observer.look(Rect::new(400, 300, 1000, 1000));
    assert_eq!(close.map.part, Rect::new(400, 300, 80, 20));
    assert_eq!((close.image.width, close.image.height), (80, 20));
}

/// On a screen with two pixels for each of the page's.
#[test]
fn crops_of_a_fine_frame_are_reduced_to_the_pages_own_pixels() {
    let mut image = Image {
        width: 1200,
        height: 800,
        rgb: vec![200; 1200 * 800 * 3],
    };
    let geometry = Geometry {
        scale: Point::new(2.0, 2.0),
        ..Geometry::default()
    };
    let mut observer = Observer::new(ObserveOptions::default());
    let start = Instant::now();
    observer.push(&mut image.clone(), geometry, 0, start);
    let first = observer.take(start + ms(100)).unwrap();
    assert_eq!(first.views[0].image.width, 600);
    paint(&mut image, Rect::new(640, 400, 32, 32), 0);
    observer.push(&mut image, geometry, 0, start + ms(1000));
    let o = observer.take(start + ms(1100)).unwrap();
    let view = &o.views[0];
    assert_eq!((view.map.part.width, view.image.width), (400, 200));
    let middle = view.map.viewport_to_image(Point::new(328.0, 208.0));
    let at = (middle.y as u32 * view.image.width + middle.x as u32) as usize * 3;
    assert_eq!(view.image.rgb[at], 0);
}

#[test]
fn slow_drift_adds_up() {
    let mut sim = Sim::new(options());
    // One level darker every quarter of a second: never a visible step.
    sim.run(20_000, |s, t| {
        let level = 240 - (t / 250) as u8;
        paint(s, Rect::new(64, 64, 64, 64), level);
        true
    });
    sim.still(3000);
    assert!(
        !sim.got.is_empty() && sim.got.len() < 20,
        "{}",
        sim.got.len()
    );
    sim.assert_in_step();
}

#[test]
fn a_blinking_caret_goes_quiet() {
    let mut sim = Sim::new(options());
    sim.run(60_000, |s, t| {
        let on = (t / 500).is_multiple_of(2);
        paint(s, Rect::new(200, 200, 2, 18), if on { 0 } else { 240 });
        t % 500 < 33
    });
    assert!(sim.got.len() <= 3, "{:?}", sim.causes());
    let early = sim.got.iter().all(|(at, _)| *at < 3000);
    assert!(early, "still reported after 3 s");
}

#[test]
fn text_typed_at_a_blinking_caret_is_reported_at_once() {
    let mut sim = Sim::new(options());
    let mut typed = 0;
    let caret = |s: &mut Image, t: u64, typed: u32| {
        let on = (t / 500).is_multiple_of(2);
        let at = Rect::new(200 + typed * 9, 200, 2, 18);
        paint(s, at, if on { 0 } else { 240 });
    };
    sim.run(10_000, |s, t| {
        caret(s, t, typed);
        t % 500 < 33
    });
    sim.got.clear();
    let at = (sim.now - sim.start).as_millis() as u64;
    sim.run(4000, |s, t| {
        if t == 0 {
            typed = 1;
            paint(s, Rect::new(200, 200, 9, 18), 240);
            paint(s, Rect::new(201, 204, 6, 12), 30);
        }
        caret(s, t, typed);
        t % 500 < 33
    });
    assert!(sim.got[0].0 - at < 100, "after {} ms", sim.got[0].0 - at);
    assert!(sim.got.len() <= 4, "{}", sim.got.len());
}

#[test]
fn an_endless_spinner_is_shown_ever_less_often() {
    let mut sim = Sim::new(options());
    sim.run(120_000, |s, t| {
        spinner(s, SPINNER, t);
        true
    });
    let at: Vec<u64> = sim.got.iter().map(|(at, _)| at / 1000).collect();
    assert!((3..=8).contains(&at.len()), "{at:?}");
    assert!(
        sim.causes()
            .iter()
            .all(|c| matches!(c, Cause::StillMoving | Cause::Resync))
    );
    // Never silent for longer than the limit.
    assert!(at.windows(2).all(|w| w[1] - w[0] <= 31), "{at:?}");
}

/// One that keeps coming back to the state that was sent needs no more
/// reports at all, until it stops somewhere else.
#[test]
fn a_spinner_that_repeats_itself_is_shown_once() {
    let mut sim = Sim::new(options());
    sim.run(60_000, |s, t| {
        spinner(s, SPINNER, t % (33 * 26));
        true
    });
    assert!(sim.got.len() <= 2, "{:?}", sim.causes());
    sim.got.clear();
    sim.once(SPINNER, 0);
    sim.still(2000);
    assert_eq!(sim.got.len(), 1);
    sim.assert_in_step();
}

#[test]
fn a_spinner_that_ends_is_reported_with_its_last_state() {
    let mut sim = Sim::new(options());
    sim.run(25_000, |s, t| {
        spinner(s, SPINNER, t);
        true
    });
    sim.got.clear();
    let at = (sim.now - sim.start).as_millis() as u64;
    // The result takes the spinner's place, and nothing is drawn after.
    sim.once(SPINNER, 120);
    sim.still(5000);
    assert_eq!(sim.causes(), [Cause::Change]);
    assert!(sim.got[0].0 - at < 150, "after {} ms", sim.got[0].0 - at);
    sim.assert_in_step();
}

#[test]
fn a_change_elsewhere_does_not_wait_for_the_spinner() {
    let mut sim = Sim::new(options());
    let button = Rect::new(40, 250, 60, 20);
    sim.run(10_000, |s, t| {
        spinner(s, SPINNER, t);
        true
    });
    sim.got.clear();
    let at = (sim.now - sim.start).as_millis() as u64;
    sim.run(1500, |s, t| {
        spinner(s, SPINNER, t);
        paint(s, button, 0);
        true
    });
    let (when, o) = &sim.got[0];
    assert!(when - at <= 100, "after {} ms", when - at);
    assert!(o.views.iter().any(|v| v.map.part.contains(&button)));
    // Told that something else is still going on, and where.
    assert!(o.moving.iter().any(|r| r.overlaps(&SPINNER)));
}

#[test]
fn a_change_inside_a_moving_region_arrives_within_the_limit() {
    let mut sim = Sim::new(options());
    // A video with a caption that changes once, while the video goes on.
    let video = Rect::new(96, 96, 160, 96);
    let caption = Rect::new(100, 160, 100, 20);
    sim.run(100_000, |s, t| {
        spinner(s, video, t);
        paint(s, caption, if t < 50_000 { 200 } else { 10 });
        true
    });
    let seen = sim.got.iter().find(|(at, _)| *at >= 50_200);
    let (at, _) = seen.expect("the new caption");
    assert!(*at < 50_200 + 31_000, "after {at} ms");
    let i = ((165 * W + 150) * 3) as usize;
    assert_eq!(sim.received.rgb[i], 10);
}

#[test]
fn something_that_wanders_is_reported_too() {
    let mut sim = Sim::new(options());
    // Never in one place long enough to be overdue there.
    sim.run(60_000, |s, t| {
        s.rgb.fill(240);
        let x = (t / 33 * 5 % (W as u64 - 40)) as u32;
        paint(s, Rect::new(x, 100, 40, 40), (t / 33 % 101) as u8);
        true
    });
    // Each time also where it had been, once it has left there.
    assert!((3..=14).contains(&sim.got.len()), "{}", sim.got.len());
}

#[test]
fn a_transition_is_reported_once_at_its_end() {
    let mut sim = Sim::new(options());
    sim.run(2000, |s, t| {
        let shown = t.min(250) as u32;
        paint(
            s,
            Rect::new(100, 60, 200, 20 + shown / 2),
            (240 - shown / 2) as u8,
        );
        t <= 283
    });
    assert_eq!(sim.got.len(), 1, "{:?}", sim.causes());
    sim.assert_in_step();
}

#[test]
fn a_list_that_fills_up_is_not_reported_row_by_row() {
    let mut sim = Sim::new(options());
    sim.run(2000, |s, t| {
        let row = (t / 100) as u32;
        if t % 100 < 33 && row < 10 {
            paint(s, Rect::new(10, row * 32 + 4, 300, 20), 60);
            return true;
        }
        false
    });
    assert!(sim.got.len() <= 5, "{}", sim.got.len());
    sim.assert_in_step();
}

#[test]
fn navigation_resize_and_loss_send_a_whole_frame() {
    let mut sim = Sim::new(options());
    // Even if the new page looks the same.
    sim.document = 1;
    sim.push();
    sim.still(1000);
    sim.geometry.scale = Point::new(1.25, 1.25);
    sim.push();
    // Not cut to the receiver's size here: it is only counted.
    sim.now += ms(100);
    let resized = sim.observer.take(sim.now).unwrap();
    assert!(resized.overview && resized.cause == Cause::Resize);
    sim.geometry.scale = Point::new(1.0, 1.0);
    sim.push();
    sim.still(1000);
    // No frame comes after this one: the page is still.
    sim.observer.reset(sim.now);
    sim.still(1000);
    assert_eq!(
        sim.causes(),
        [Cause::Navigation, Cause::Resize, Cause::Lost]
    );
    assert!(sim.got.iter().all(|(_, o)| o.overview));

    let mut other = Image {
        width: 100,
        height: 80,
        rgb: vec![1; 100 * 80 * 3],
    };
    sim.observer.push(&mut other, sim.geometry, 1, sim.now);
    let o = sim.observer.take(sim.now + ms(100)).unwrap();
    assert_eq!((o.cause, o.views[0].image.width), (Cause::Resize, 100));
}

/// A browser that starts slowly draws a new page in another size at first.
#[test]
fn a_page_that_gets_its_size_before_it_was_shown_is_new_and_not_resized() {
    let start = Instant::now();
    let mut observer = Observer::new(options());
    let frame = |width, height| Image {
        width,
        height,
        rgb: vec![240; (width * height * 3) as usize],
    };
    observer.push(&mut frame(100, 80), Geometry::default(), 0, start);
    let settled = start + ms(40);
    observer.push(&mut frame(W, H), Geometry::default(), 0, settled);
    assert!(
        observer.take(start + ms(70)).is_none(),
        "it waits anew from the size it has"
    );
    let o = observer.take(settled + ms(100)).unwrap();
    assert_eq!((o.cause, o.views[0].image.width), (Cause::First, W));
    assert!(observer.due().is_none(), "and it is told once");
}

#[test]
fn a_page_that_never_rests_is_still_shown_after_opening() {
    let mut sim = Sim::new(options());
    sim.document = 1;
    sim.run(3000, |s, t| {
        spinner(s, Rect::new(0, 0, W, H), t);
        true
    });
    assert_eq!(sim.got[0].1.cause, Cause::Navigation);
    assert!(sim.got[0].0 < 500 + 1100);
}

#[test]
fn after_a_minute_the_next_change_is_a_whole_frame() {
    let mut sim = Sim::new(options());
    sim.still(70_000);
    assert!(sim.got.is_empty());
    sim.once(Rect::new(10, 10, 20, 20), 0);
    sim.still(1000);
    sim.once(Rect::new(10, 10, 20, 20), 99);
    sim.still(1000);
    assert_eq!(sim.causes(), [Cause::Resync, Cause::Change]);
    assert!(sim.got[0].1.overview && !sim.got[1].1.overview);
}

/// Nothing is ever lost for good: whatever happens, and in whatever order,
/// the receiver ends up with what is on the page.
#[test]
fn the_receiver_always_catches_up() {
    for seed in 1..40u64 {
        let mut r = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut next = move |n: u64| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r % n
        };
        let mut sim = Sim::new(options());
        for _ in 0..6 {
            let spin = next(2) == 0;
            let (fast, rate) = (next(3) == 0, 1 + next(20));
            sim.run(500 + next(5000), |s, t| {
                let mut drew = false;
                if spin {
                    spinner(s, SPINNER, t);
                    drew = true;
                }
                if fast || next(rate) == 0 {
                    let (x, y) = (next(W as u64 - 60) as u32, next(H as u64 - 40) as u32);
                    let size = Rect::new(x, y, 1 + next(60) as u32, 1 + next(40) as u32);
                    paint(s, size, next(256) as u8);
                    drew = true;
                }
                drew
            });
        }
        // Everything comes to rest; the longest quiet asked for is 1.5 s.
        sim.still(2000);
        assert_eq!(sim.observer.due(), None);
        sim.assert_in_step();
        assert!(sim.pixels_sent() > 0);
    }
}

#[test]
fn two_pictures_are_compared_as_an_observer_would() {
    let before = Image {
        width: W,
        height: H,
        rgb: vec![240; (W * H * 3) as usize],
    };
    let mut now = before.clone();
    let compare = |now: &Image| {
        since(
            &before,
            now,
            Geometry::default(),
            &ObserveOptions {
                least: 32,
                ..options()
            },
        )
    };
    assert_eq!(compare(&now), Since::Nothing);
    // A stray pixel is no change; two places far apart are two parts.
    now.blank(Rect::new(5, 5, 1, 1), [0; 3]);
    assert_eq!(compare(&now), Since::Nothing);
    let places = [Rect::new(20, 20, 30, 10), Rect::new(400, 280, 40, 20)];
    for place in places {
        now.blank(place, [0; 3]);
    }
    let Since::Parts(parts) = compare(&now) else {
        panic!()
    };
    assert_eq!(parts.len(), 2);
    for part in &parts {
        assert!(
            places.iter().any(|p| part.map.part.contains(p)),
            "{:?}",
            part.map.part
        );
        assert_eq!(
            part.image,
            now.crop(part.map.part, part.image.width, part.image.height)
        );
    }
    now.blank(Rect::new(0, 0, W, H - 40), [90; 3]);
    assert_eq!(compare(&now), Since::Most);
    assert_eq!(compare(&now.reduced(2)), Since::Most);
}
