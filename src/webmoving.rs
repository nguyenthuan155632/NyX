//! What of a page moves all the time, such as a spinner, so that it is not
//! sent as a change with every picture. It takes a few pictures one after the
//! other to know. A part counts only while it moves on and still looks at times
//! as it did when the agent was given it: a text that changed beside a spinner,
//! or under it, is a change as ever.

use std::time::Duration;

use nyx_sight::Image;
use nyx_sight::coords::Rect;
use nyx_sight::diff::{Grid, Tolerance, compare};

/// Time between two pictures. Not always the same, or what turns at that pace
/// would stand still.
const GAPS: [Duration; 2] = [Duration::from_millis(110), Duration::from_millis(170)];
/// Gaps after which something that moves is told from something that opens, and
/// most of them: about two seconds, in which most things that turn come round,
/// and more than once, as a part of the way is missed between two pictures.
const SOME: usize = 4;
const MOST: usize = 11;
/// Side of a tile, as pictures are compared elsewhere.
const TILE: u32 = 32;
/// Changed samples of a tile up to which it may be a text caret.
const CARET: u32 = 3 * 128;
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
                let near = touch(&self.grid(), tile, other);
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

    /// When the next picture is to be taken; `None` once enough is known.
    pub fn next(&self) -> Option<Duration> {
        let owed = &self.owed;
        // All is as it was again.
        if self.gaps >= MOST || (self.gaps > 0 && owed.iter().all(|n| *n == 0)) {
            return None;
        }
        let moving = self.moving();
        let near = |tile: usize| (0..owed.len()).filter(move |&other| owed[other] > 0 && touch(&self.grid(), tile, other)).map(|other| owed[other]).sum::<u32>();
        let on = self.gaps < 2
            || (self.gaps < SOME && self.changed.iter().any(|bits| bits & 3 != 0))
            || moving.iter().any(|&tile| self.is_new(tile))
            // It can still be on its way back: beside what moves, or a caret.
            || (0..owed.len()).any(|tile| owed[tile] > 0 && !self.back[tile] && !moving.contains(&tile) && (near(tile) <= CARET || moving.iter().any(|&m| touch(&self.grid(), m, tile))));
        on.then_some(GAPS[self.gaps % 2])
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

/// Whether two tiles are the same or beside each other.
fn touch(grid: &Grid, a: usize, b: usize) -> bool {
    let at = |tile: usize| (tile as u32 % grid.columns, tile as u32 / grid.columns);
    let ((ax, ay), (bx, by)) = (at(a), at(b));
    ax.abs_diff(bx) < 2 && ay.abs_diff(by) < 2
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
                let near = touch(grid, tile, other);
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
            assert!(changed.is_empty() && !only.is_empty() && taken <= MOST + 1, "{was} {from}: {changed:?} {only:?}");
        }
        // A caret, which only has two states.
        let caret = |i: &mut Image, t: u32| i.blank(Rect::new(40, 40, 2, 20), if t % 8 < 4 { [0; 3] } else { [250; 3] });
        for (was, from) in [(0, 4), (4, 1), (0, 6)] {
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
}
