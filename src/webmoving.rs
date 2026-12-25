//! What of a page moves all the time, such as a spinner, so that it is not
//! sent as a change with every picture. It takes a few pictures one after the
//! other to know. A part counts only while it moves on and still looks at times
//! as it did when the agent was given it: a text that changed beside a spinner,
//! or under it, is a change as ever.

use std::time::Duration;

use nyx_sight::Image;
use nyx_sight::coords::Rect;
use nyx_sight::diff::{Grid, Tolerance, compare};

/// Time between two pictures. Not two by turns: with what a picture takes itself,
/// they came at three or so places of what turns once a second, and the rest of
/// the way was never seen. So that these leave out no quarter of it, for all that
/// comes round in half a second to one and a half and pictures that take up to a
/// quarter of a second.
const GAPS: [Duration; MOST] = {
    let ms = [130, 200, 100, 130, 180, 130, 70, 80, 80, 60, 130];
    let mut gaps = [Duration::ZERO; MOST];
    let mut n = 0;
    while n < MOST {
        gaps[n] = Duration::from_millis(ms[n]);
        n += 1;
    }
    gaps
};
/// Gaps after which something that moves is told from something that opens, and
/// most of them.
const SOME: usize = 4;
const MOST: usize = 11;
/// The most when only a little of what moves never was as before: likely it was
/// just not seen so, as pictures take longer on a busy Mac.
const MORE: usize = 2 * MOST;
/// Side of a tile, as pictures are compared elsewhere.
const TILE: u32 = 32;
/// Changed samples of a tile up to which it may be a text caret.
const CARET: u32 = 3 * 128;
/// Most dots across a caret that is higher, or lies in two tiles: a sharp screen
/// draws one of 2 x 18 pixels with 144 dots.
const THIN: u32 = 6;
/// Samples of a tile that may be as they never were before: the soft edges of
/// what turns fall elsewhere each time.
const EDGES: usize = 64;
/// The same with those that are between two looks of that dot since, as the ends
/// of an arc are when it passed there.
const SOFT: usize = 4 * EDGES;

/// The pictures taken so far.
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    /// As the agent was given it.
    before: Image,
    last: Image,
    /// The gaps in which each tile changed, one bit for each.
    changed: Vec<u16>,
    gaps: usize,
    /// How much of each tile is not as in `before`, and whether it was so again
    /// after it was not: a caret is.
    owed: Vec<u32>,
    back: Vec<bool>,
    /// How far each sample stayed from what it was in `before`.
    off: Vec<u8>,
    /// The least and the most each sample was since.
    range: Vec<(u8, u8)>,
}

impl Motion {
    /// Both of one size.
    pub fn new(before: Image, now: Image) -> Motion {
        let off = before.rgb.iter().zip(&now.rgb).map(|(a, b)| a.abs_diff(*b)).collect();
        let grid = Grid::new(now.width, now.height, TILE);
        let mut owed = Vec::new();
        compare(&before, &now, &grid, &Tolerance::EXACT, &mut owed);
        Motion { changed: vec![0; grid.len()], gaps: 0, back: vec![false; grid.len()], owed, off, range: now.rgb.iter().map(|v| (*v, *v)).collect(), before, last: now }
    }

    fn grid(&self) -> Grid {
        Grid::new(self.last.width, self.last.height, TILE)
    }

    /// Takes in the next picture; false when it has another size.
    pub fn takes(&mut self, image: Image) -> bool {
        if image.bounds() != self.last.bounds() {
            return false;
        }
        let mut changed = Vec::new();
        compare(&self.last, &image, &self.grid(), &Tolerance::EXACT, &mut changed);
        for (bits, n) in self.changed.iter_mut().zip(changed) {
            *bits = *bits << 1 | u16::from(n > 0);
        }
        for ((off, was), is) in self.off.iter_mut().zip(&self.before.rgb).zip(&image.rgb) {
            *off = (*off).min(was.abs_diff(*is));
        }
        for ((least, most), is) in self.range.iter_mut().zip(&image.rgb) {
            (*least, *most) = ((*least).min(*is), (*most).max(*is));
        }
        let was = std::mem::take(&mut self.owed);
        compare(&self.before, &image, &self.grid(), &Tolerance::EXACT, &mut self.owed);
        for ((back, was), is) in self.back.iter_mut().zip(was).zip(&self.owed) {
            *back |= was > 0 && *is == 0;
        }
        self.last = image;
        self.gaps += 1;
        true
    }

    /// The tiles that move on, with those beside them that did and rest: what
    /// turns is not everywhere at once.
    fn moving(&self) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.changed.len()).filter(|&tile| self.changed[tile] & 3 == 3).collect();
        let mut rest: Vec<usize> = (0..self.changed.len()).filter(|&tile| self.changed[tile] & 3 != 3 && self.changed[tile].count_ones() > 1).collect();
        let mut at = 0;
        while at < all.len() {
            let tile = all[at];
            rest.retain(|&other| {
                let near = self.grid().touch(tile, other);
                if near {
                    all.push(other);
                }
                !near
            });
            at += 1;
        }
        all
    }

    /// Whether `tile` never looked as before since.
    fn is_new(&self, tile: usize) -> bool {
        let r = self.grid().rect(tile);
        let (stride, x) = (self.last.stride(), r.x as usize * 3);
        let (mut new, mut soft) = (0, 0);
        for y in r.y as usize..r.bottom() as usize {
            for at in y * stride + x..y * stride + x + r.width as usize * 3 {
                if self.off[at] > Tolerance::EXACT.level {
                    let (least, most) = self.range[at];
                    *(if (least..=most).contains(&self.before.rgb[at]) { &mut soft } else { &mut new }) += 1;
                }
            }
        }
        new > EDGES || new + soft > SOFT
    }

    /// Whether of something that moves only a few tiles are new. One that was not
    /// there before is new in most.
    fn is_unsure(&self, moving: &[usize]) -> bool {
        let (grid, mut left) = (self.grid(), moving.to_vec());
        while let Some(first) = left.pop() {
            let mut one = vec![first];
            let mut at = 0;
            while at < one.len() {
                let tile = one[at];
                one.extend(left.extract_if(.., |other| grid.touch(tile, *other)));
                at += 1;
            }
            let new = one.iter().filter(|&&tile| self.is_new(tile)).count();
            if new > 0 && 2 * new < one.len() {
                return true;
            }
        }
        false
    }

    /// Whether what is not as before in `tile` and those around it is one upright
    /// line, as a caret is.
    fn is_line(&self, tile: usize) -> bool {
        let grid = self.grid();
        let (mut from, mut to) = ((u32::MAX, u32::MAX), (0, 0));
        for r in (0..self.owed.len()).filter(|&other| self.owed[other] > 0 && grid.touch(tile, other)).map(|other| grid.rect(other)) {
            for y in r.y..r.bottom() {
                for x in r.x..r.right() {
                    let at = y as usize * self.last.stride() + x as usize * 3;
                    if self.before.rgb[at..at + 3] != self.last.rgb[at..at + 3] {
                        (from, to) = ((from.0.min(x), from.1.min(y)), (to.0.max(x + 1), to.1.max(y + 1)));
                    }
                }
            }
        }
        let (wide, high) = (to.0.saturating_sub(from.0), to.1.saturating_sub(from.1));
        (1..=THIN).contains(&wide) && high > 2 * wide
    }

    /// When the next picture is to be taken; `None` once enough is known.
    pub fn next(&self) -> Option<Duration> {
        let owed = &self.owed;
        // All is as it was again.
        if self.gaps >= MORE || (self.gaps > 0 && owed.iter().all(|n| *n == 0)) {
            return None;
        }
        let moving = self.moving();
        if self.gaps >= MOST && !self.is_unsure(&moving) {
            return None;
        }
        let near = |tile: usize| (0..owed.len()).filter(move |&other| owed[other] > 0 && self.grid().touch(tile, other)).map(|other| owed[other]).sum::<u32>();
        let on = self.gaps < 2
            || (self.gaps < SOME && self.changed.iter().any(|bits| bits & 3 != 0))
            || moving.iter().any(|&tile| self.is_new(tile))
            // It can still be on its way back: beside what moves, or a caret.
            || (0..owed.len()).any(|tile| owed[tile] > 0 && !self.back[tile] && !moving.contains(&tile) && (near(tile) <= CARET || self.is_line(tile) || moving.iter().any(|&m| self.grid().touch(m, tile))));
        on.then(|| GAPS[self.gaps % MOST])
    }

    /// What the agent was given, the last picture with what only moves as it was
    /// in that, and where it is, in dots.
    pub fn ends(self) -> (Image, Image, Vec<Rect<u32>>) {
        let grid = self.grid();
        let mut now = self.last.clone();
        let moving = self.moving();
        let only: Vec<usize> = (0..self.back.len()).filter(|&tile| self.back[tile] || (moving.contains(&tile) && !self.is_new(tile))).collect();
        for &tile in &only {
            now.copy_part(&self.before, grid.rect(tile));
        }
        (self.before, now, places(&grid, &only))
    }
}

/// `tiles` as one part for all that touch.
fn places(grid: &Grid, tiles: &[usize]) -> Vec<Rect<u32>> {
    let mut left: Vec<usize> = tiles.to_vec();
    let mut out = Vec::new();
    while let Some(first) = left.pop() {
        let mut open = vec![first];
        let (mut from, mut to) = ((u32::MAX, u32::MAX), (0, 0));
        while let Some(tile) = open.pop() {
            let r = grid.rect(tile);
            from = (from.0.min(r.x), from.1.min(r.y));
            to = (to.0.max(r.right()), to.1.max(r.bottom()));
            left.retain(|&other| {
                let near = grid.touch(tile, other);
                if near {
                    open.push(other);
                }
                !near
            });
        }
        out.push(Rect::new(from.0, from.1, to.0 - from.0, to.1 - from.1));
    }
    out.sort_by_key(|r| (r.y, r.x));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Image {
        Image { width: 640, height: 480, rgb: vec![250; 640 * 480 * 3] }
    }

    fn drawn(draw: impl Fn(&mut Image, u32), t: u32) -> Image {
        let mut image = blank();
        draw(&mut image, t);
        image
    }

    /// A bar in one of eight places, from left to right.
    fn spinner(image: &mut Image, t: u32) {
        image.blank(Rect::new(320 + t % 8 * 8, 320, 8, 32), [30; 3]);
    }

    /// Looks at a page that is drawn by `draw`, against `before`: the tiles
    /// that changed, those that only move, and how many pictures it took.
    fn look(before: &Image, draw: impl Fn(&mut Image, u32)) -> (Vec<usize>, Vec<Rect<u32>>, usize) {
        let mut motion = Motion::new(before.clone(), drawn(&draw, 0));
        let mut taken = 1;
        while motion.next().is_some() {
            assert!(motion.takes(drawn(&draw, taken as u32)));
            taken += 1;
        }
        let (_, now, only) = motion.ends();
        let mut changed = Vec::new();
        compare(before, &now, &Grid::new(640, 480, TILE), &Tolerance::EXACT, &mut changed);
        (changed.iter().enumerate().filter(|(_, n)| **n > 0).map(|(i, _)| i).collect(), only, taken)
    }

    /// The tile at the left end of the bar.
    const LEFT: usize = 10 * 20 + 10;

    #[test]
    fn what_always_moves_is_no_change_wherever_it_was() {
        for (was, from) in [(0, 0), (5, 0), (2, 3), (7, 6), (3, 5)] {
            let (changed, only, taken) = look(&drawn(spinner, was), |i, t| spinner(i, t + from));
            assert!(changed.is_empty() && !only.is_empty() && taken <= MORE + 1, "{was} {from}: {changed:?} {only:?}");
        }
        // A caret, which only has two states.
        let caret = |i: &mut Image, t: u32| i.blank(Rect::new(40, 40, 2, 20), if t % 8 < 4 { [0; 3] } else { [250; 3] });
        for (was, from) in [(0, 4), (4, 1), (0, 6)] {
            assert_eq!(look(&drawn(caret, was), |i, t| caret(i, t + from)).0, [0; 0], "{was} {from}");
        }
        // On a sharp screen, in two tiles, and seen first just as it went.
        let caret = |i: &mut Image, t: u32| i.blank(Rect::new(48, 40, 4, 36), if t % 12 < 6 { [0; 3] } else { [250; 3] });
        for (was, from) in [(0, 6), (6, 0), (0, 7), (3, 6)] {
            assert_eq!(look(&drawn(caret, was), |i, t| caret(i, t + from)).0, [0; 0], "{was} {from}");
        }
        // Nothing moves: that is known soon.
        let text = |i: &mut Image, _| i.blank(Rect::new(40, 40, 60, 20), [0; 3]);
        assert_eq!(look(&blank(), text), (vec![21, 22, 23], vec![], 3));
    }

    #[test]
    fn what_changes_beside_or_under_it_is_told() {
        let before = drawn(spinner, 5);
        let beside = |i: &mut Image, t: u32| {
            spinner(i, t);
            i.blank(Rect::new(330, 356, 20, 6), [0; 3]);
        };
        assert_eq!(look(&before, beside).0, [LEFT + 20]);
        // A text the bar goes over, in the same tile, darker or lighter.
        let over = |text: u8| {
            move |i: &mut Image, t: u32| {
                i.blank(Rect::new(324, 330, 24, 10), [text; 3]);
                spinner(i, t);
            }
        };
        for (was, is) in [(200, 250), (200, 100), (0, 200)] {
            assert_eq!(look(&drawn(over(was), 6), over(is)).0, [LEFT], "{was} to {is}");
        }
    }

    #[test]
    fn what_comes_to_rest_or_stops_is_told() {
        // Something that opens and is open then.
        let opens = |i: &mut Image, t: u32| i.blank(Rect::new(64, 64, 64, 8 + t.min(3) * 8), [90; 3]);
        let (changed, only, _) = look(&blank(), opens);
        assert!(!changed.is_empty() && only.is_empty());
        // Slower than all of the looks: then it is one that moves, and is told
        // by the next look.
        let slow = |i: &mut Image, t: u32| i.blank(Rect::new(64, 64, 64, t * 4), [90; 3]);
        assert!(!look(&blank(), slow).1.is_empty());
        assert!(!look(&blank(), |i, t| slow(i, t + 20)).0.is_empty());
        // Beside a spinner as well.
        let both = |i: &mut Image, t: u32| {
            spinner(i, t);
            i.blank(Rect::new(352, 352, 32, t.min(3) * 10), [90; 3]);
        };
        look(&drawn(spinner, 0), both);
        assert_eq!(look(&drawn(spinner, 0), |i, t| both(i, t + 8)).0, [LEFT + 21]);
        // A spinner that is gone.
        assert_eq!(look(&drawn(spinner, 0), |_, _| {}), (vec![LEFT], vec![], 3));
    }

    /// A ring of 84 dots with a quarter of its own colour, turned by `turn`: a
    /// browser draws it once and turns the picture of it, so that its edges are
    /// never quite the same.
    fn ring(image: &mut Image, turn: f64) {
        const SIDE: usize = 88;
        static DRAWN: std::sync::OnceLock<Vec<[f64; 3]>> = std::sync::OnceLock::new();
        let drawn = DRAWN.get_or_init(|| {
            let dot = |n: usize| {
                let mut sum = [0.0f64; 3];
                for i in 0..64 {
                    let at = |n: usize, i: usize| n as f64 + (i as f64 + 0.5) / 8.0 - SIDE as f64 / 2.0;
                    let (x, y) = (at(n % SIDE, i % 8), at(n / SIDE, i / 8));
                    let own = y < 0.0 && x.abs() < -y;
                    let of = if !(32.0..42.0).contains(&x.hypot(y)) { [250.0; 3] } else if own { [0.0, 102.0, 204.0] } else { [221.0; 3] };
                    sum = [0, 1, 2].map(|c: usize| sum[c] + of[c] / 64.0);
                }
                sum
            };
            (0..SIDE * SIDE).map(dot).collect()
        });
        let (sin, cos) = (turn * std::f64::consts::TAU).sin_cos();
        let half = SIDE as f64 / 2.0;
        for n in 0..SIDE * SIDE {
            let (x, y) = ((n % SIDE) as f64 + 0.5 - half, (n / SIDE) as f64 + 0.5 - half);
            let (u, v) = (x * cos + y * sin + half - 0.5, y * cos - x * sin + half - 0.5);
            let near = |x: f64, y: f64| {
                let inside = |at: f64| (0.0..SIDE as f64).contains(&at);
                if inside(x) && inside(y) { drawn[y as usize * SIDE + x as usize] } else { [250.0; 3] }
            };
            let (left, top) = (u.floor(), v.floor());
            let (a, b) = (u - left, v - top);
            let dots = [near(left, top), near(left + 1.0, top), near(left, top + 1.0), near(left + 1.0, top + 1.0)];
            let share = [(1.0 - a) * (1.0 - b), a * (1.0 - b), (1.0 - a) * b, a * b];
            let at = ((38 + n / SIDE) * 640 + 78 + n % SIDE) * 3;
            for (c, to) in image.rgb[at..at + 3].iter_mut().enumerate() {
                *to = (0..4).map(|i| dots[i][c] * share[i]).sum::<f64>().round() as u8;
            }
        }
    }

    #[test]
    fn a_ring_is_no_change_at_whatever_pace_it_turns() {
        let mut told = Vec::new();
        let mut seed = 7u64;
        let mut some = move |most: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % most
        };
        // How long it takes to come round, and how long a picture takes at the
        // least and at the most.
        for (round, takes, late) in [(1100, 240, 1), (1000, 200, 1), (1000, 60, 1), (800, 120, 1), (800, 15, 1), (650, 90, 1), (1400, 30, 1), (1100, 40, 300), (1000, 20, 400), (900, 60, 300), (800, 40, 400)] {
            for start in (0..round).step_by(round as usize / 6) {
                let turned = |at: u64| drawn(|i, _| ring(i, at as f64 / round as f64), 0);
                let before = turned(start);
                let mut at = start + 700;
                let mut motion = Motion::new(before.clone(), turned(at));
                while let Some(gap) = motion.next() {
                    at += gap.as_millis() as u64 + takes + some(late);
                    assert!(motion.takes(turned(at)));
                }
                let (_, now, _) = motion.ends();
                let mut changed = Vec::new();
                compare(&before, &now, &Grid::new(640, 480, TILE), &Tolerance::EXACT, &mut changed);
                if changed.iter().any(|n| *n > 0) {
                    told.push((round, takes, late, start));
                }
            }
        }
        assert!(told.is_empty(), "{told:?}");
    }
}
