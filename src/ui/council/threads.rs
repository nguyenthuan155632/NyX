//! The figure of a Council: one thread for each participant. They run as one
//! line where all stand for the same text, and apart where they do not. One
//! function draws it in every size: between two terminals, beside the titles
//! and through the whole plan.

use super::colors::{Palette, SEATS, mix};
use crate::scene::{Font, Label, Prim, Quad, Rect, Rgba};

/// How the threads run through one row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Shape {
    /// All stand for the same text.
    #[default]
    Agree,
    /// The same, and this lane keeps a concern.
    Concern(u8),
    /// They agree on a part, or someone has still to sign.
    Part,
    /// A lens.
    Dispute,
    /// Only this lane has it: the others pass at a distance.
    Only(u8),
    /// Nobody answered: all end in front of a gap.
    Open,
    /// Nobody sees what the others do. `true`: that rests on the agents.
    Sealed(bool),
    /// Decided by the person.
    Yours,
    /// The same, over the objection of these lanes, one bit each.
    Over(u8),
    Later,
    /// A test on which it rests has failed.
    Shaken,
    Replaced,
    /// No row: they talk, and there is no point yet.
    Talk,
    /// This lane ends here.
    Ended(u8),
}

impl Shape {
    /// What is worst comes last: of a group of rows that has no room for
    /// each, the worst is drawn.
    pub fn weight(self) -> u8 {
        match self {
            Self::Replaced | Self::Talk | Self::Sealed(_) | Self::Ended(_) => 0,
            Self::Agree => 1,
            Self::Yours => 2,
            Self::Later => 3,
            Self::Concern(_) => 4,
            Self::Over(_) => 5,
            Self::Only(_) => 6,
            Self::Part => 7,
            Self::Dispute => 8,
            Self::Open => 9,
            Self::Shaken => 10,
        }
    }
}

/// A row of the figure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row {
    pub shape: Shape,
    /// Of more than two lanes, on which side of a lens each is: -1, 0 or 1.
    pub sides: [i8; SEATS],
    pub y: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lane {
    /// The number of its colour.
    pub ink: u8,
    pub gone: bool,
}

/// Where the figure is, and how it is drawn. In physical pixels but for
/// `scale`.
#[derive(Clone, Debug, PartialEq)]
pub struct Figure<'a> {
    pub lanes: &'a [Lane],
    /// The middle, and how far from it the threads part.
    pub cx: f32,
    pub d: f32,
    /// Where the line of the person begins.
    pub edge: f32,
    pub scale: f32,
    /// Between two terminals, where there is no room for signs.
    pub tight: bool,
    /// No colour tells who is who.
    pub blind: bool,
    pub paused: bool,
    /// Looking back: paler.
    pub past: bool,
    /// What is behind it.
    pub ground: Rgba,
    /// A row that has just been agreed on, and how far its threads have come
    /// together, from 0 to 1.
    pub meets: Option<(usize, f32)>,
}

/// A straight piece of a thread.
struct Run {
    x: f32,
    w: f32,
    color: Rgba,
    dash: Option<(f32, f32)>,
    y0: f32,
    y1: f32,
}

/// Draws the figure of `rows`, which follow each other from top to bottom.
pub fn threads(out: &mut Vec<Prim>, pal: &Palette, f: &Figure, rows: &[Row]) {
    let Some(last) = rows.last() else { return };
    let rows = pinched(f, rows);
    let (s, n) = (f.scale, f.lanes.len().min(SEATS));
    let pale = |c: Rgba| if f.past { mix(c, f.ground, 0.35) } else { c };
    let text = pale(pal.text);
    let color = |lane: usize| if f.blind { text } else { pale(pal.seats[f.lanes[lane].ink as usize % SEATS]) };
    let end = last.y + last.h;
    let xs: Vec<[f32; SEATS]> = rows.iter().map(|(r, pinch, at)| places(f, n, r, *pinch, *at)).collect();
    let turn = |i: usize| (if f.tight { 7.0 } else { 11.0 } * s).min(rows[i].0.h / 2.0).min(rows[i - 1].0.h / 2.0);
    let (thin, thick) = (1.7 * s, 2.0 * s);
    let mut runs: Vec<Run> = Vec::new();
    let mut bends = Vec::new();
    for (i, (r, _, _)) in rows.iter().enumerate() {
        let (y0, y1) = (r.y, rows.get(i + 1).map_or(end, |(r, _, _)| r.y));
        let m = (y0 + y1) / 2.0;
        let mut one: Option<(f32, f32)> = None;
        for lane in 0..n {
            let x = xs[i][lane];
            let comes = i > 0 && xs[i - 1][lane] != x;
            let goes = xs.get(i + 1).is_some_and(|next| next[lane] != x);
            let from = if comes { y0 + turn(i) } else { y0 };
            let to = (if goes { y1 - turn(i + 1) } else { y1 }).max(from);
            let faded = matches!(r.shape, Shape::Only(l) if l as usize != lane);
            let ink = if faded { mix(color(lane), f.ground, 0.55) } else { color(lane) };
            if comes {
                bends.push((xs[i - 1][lane], x, y0, turn(i), ink));
            }
            if x == f.cx && together(r.shape) {
                let (a, b) = one.unwrap_or((from, to));
                one = Some((a.min(from), b.max(to)));
                continue;
            }
            let dashed = f.paused || f.lanes[lane].gone || r.shape == Shape::Later || (f.blind && lane % 2 == 1);
            let dash = dashed.then_some((5.0 * s, 4.0 * s));
            let mut piece = |y0: f32, y1: f32| run(&mut runs, Run { x, w: thin, color: ink, dash, y0, y1 });
            match r.shape {
                Shape::Open => {
                    let gap = (if f.tight { 5.0 } else { 9.0 } * s).min((y1 - y0) / 4.0);
                    piece(from, (m - gap).max(from));
                    piece((m + gap).min(to), to);
                }
                Shape::Ended(l) if l as usize == lane => {
                    piece(from, m.max(from));
                    out.push(fill(Rect::new(x - 3.0 * s, m - thin / 2.0, 6.0 * s, thin), 0.0, ink));
                }
                _ => piece(from, to),
            }
        }
        if let Some((y0, y1)) = one {
            let dash = match r.shape {
                Shape::Replaced => Some((2.0 * s, 4.0 * s)),
                _ => f.paused.then_some((5.0 * s, 4.0 * s)),
            };
            run(&mut runs, Run { x: f.cx, w: thick, color: text, dash, y0, y1 });
        }
        if let Shape::Sealed(dotted) = r.shape {
            sealed(out, pal, f, (y0, y1), dotted);
        }
    }
    runs.iter().for_each(|r| straight(out, r));
    for (from, to, y, half, color) in bends {
        bend(out, (from, to), y, half, thin, color, if f.tight { 1.0 } else { 0.5 });
    }
    for (i, (r, _, _)) in rows.iter().enumerate() {
        let y1 = rows.get(i + 1).map_or(end, |(r, _, _)| r.y);
        sign(out, pal, f, r, (r.y + y1) / 2.0, &xs[i][..n], &pale);
    }
}

/// If those in the middle are one line. Else one that is there by chance, as
/// the third of five, is still itself.
fn together(shape: Shape) -> bool {
    matches!(shape, Shape::Agree | Shape::Concern(_) | Shape::Yours | Shape::Over(_) | Shape::Shaken | Shape::Replaced)
}

/// The rows, with a narrow place between two lenses: each is a lens of its own.
/// With each row, if it is such a place, and how far its threads have met.
fn pinched(f: &Figure, rows: &[Row]) -> Vec<(Row, bool, f32)> {
    let gap = if f.tight { 7.0 } else { 11.0 } * f.scale;
    let mut out: Vec<(Row, bool, f32)> = Vec::with_capacity(rows.len() + 4);
    for (i, r) in rows.iter().enumerate() {
        let mut r = *r;
        if i > 0 && r.shape == Shape::Dispute && rows[i - 1].shape == Shape::Dispute && r.h > gap * 3.0 && rows[i - 1].h > gap * 3.0 {
            out.push((Row { y: r.y - gap, h: gap * 2.0, ..r }, true, 1.0));
            r = Row { y: r.y + gap, h: r.h - gap, ..r };
        }
        let met = f.meets.filter(|(row, _)| *row == i).map_or(1.0, |(_, t)| t.clamp(0.0, 1.0));
        out.push((r, false, met));
    }
    out
}

/// Where each lane is in a row.
fn places(f: &Figure, n: usize, r: &Row, pinch: bool, met: f32) -> [f32; SEATS] {
    std::array::from_fn(|lane| {
        if lane >= n {
            return f.cx;
        }
        let side = if n < 2 { 0.0 } else { -1.0 + 2.0 * lane as f32 / (n - 1) as f32 };
        let apart = if n == 2 || r.sides == [0; SEATS] { side } else { r.sides[lane] as f32 + side * 0.18 };
        let part = match r.shape {
            _ if pinch => 0.35 * apart,
            Shape::Agree | Shape::Concern(_) | Shape::Yours | Shape::Shaken | Shape::Replaced => 0.0,
            Shape::Part => 0.38 * side,
            Shape::Dispute => apart,
            Shape::Only(l) if l as usize == lane => 0.38 * side,
            Shape::Only(_) | Shape::Sealed(_) | Shape::Ended(_) => side,
            Shape::Open => 0.6 * side,
            Shape::Over(who) if who & (1 << lane) == 0 => 0.0,
            // One in the middle of three has to leave the line as well.
            Shape::Over(_) => 0.8 * if side < 0.0 { side.min(-0.5) } else { side.max(0.5) },
            Shape::Later => 0.5 * side,
            Shape::Talk => 0.7 * side,
        };
        f.cx + f.d * (part * met + side * (1.0 - met))
    })
}

/// Adds a straight piece, to the one before it if it goes on.
fn run(runs: &mut Vec<Run>, new: Run) {
    if new.y1 <= new.y0 {
        return;
    }
    let goes_on = |r: &&mut Run| r.x == new.x && r.color == new.color && r.dash == new.dash && (r.y1 - new.y0).abs() < 0.01;
    match runs.iter_mut().rev().take(SEATS + 1).find(goes_on) {
        Some(before) => before.y1 = new.y1,
        None => runs.push(new),
    }
}

fn fill(rect: Rect, radius: f32, color: Rgba) -> Prim {
    Prim::Quad(Quad::fill(rect, radius, color))
}

fn straight(out: &mut Vec<Prim>, r: &Run) {
    let x = r.x - r.w / 2.0;
    let Some((on, off)) = r.dash else {
        out.push(fill(Rect::new(x, r.y0, r.w, r.y1 - r.y0), 0.0, r.color));
        return;
    };
    let mut y = r.y0;
    while y < r.y1 {
        out.push(fill(Rect::new(x, y, r.w, on.min(r.y1 - y)), 0.0, r.color));
        y += on + off;
    }
}

/// A thread that goes over from one place to another around `y`: two quarter
/// turns, laid of short upright pieces that overlap.
fn bend(out: &mut Vec<Prim>, (from, to): (f32, f32), y: f32, half: f32, w: f32, color: Rgba, step: f32) {
    let n = ((to - from).abs() / (w * step)).ceil().max(1.0);
    // Where a smooth step has come to `v`.
    let at = |v: f32| 0.5 - ((1.0 - 2.0 * v).clamp(-1.0, 1.0).asin() / 3.0).sin();
    for k in 0..n as usize {
        let (a, b) = (k as f32 / n, (k + 1) as f32 / n);
        let (top, bottom) = (y - half + 2.0 * half * at(a), y - half + 2.0 * half * at(b));
        let x = from + (to - from) * (a + b) / 2.0;
        out.push(fill(Rect::new(x - w / 2.0, top - w / 2.0, w, bottom - top + w), w / 2.0, color));
    }
}

/// A line between two points, of pieces that overlap.
fn stroke(out: &mut Vec<Prim>, a: (f32, f32), b: (f32, f32), w: f32, color: Rgba) {
    let n = ((b.0 - a.0).abs().min((b.1 - a.1).abs()) / (w * 0.5)).ceil().max(1.0);
    let at = |k: f32| (a.0 + (b.0 - a.0) * k / n, a.1 + (b.1 - a.1) * k / n);
    for k in 0..n as usize {
        let (p, q) = (at(k as f32), at(k as f32 + 1.0));
        let (x, y) = (p.0.min(q.0), p.1.min(q.1));
        out.push(fill(Rect::new(x - w / 2.0, y - w / 2.0, (p.0 - q.0).abs() + w, (p.1 - q.1).abs() + w), w / 2.0, color));
    }
}

/// The dark ground between threads that may not touch.
fn sealed(out: &mut Vec<Prim>, pal: &Palette, f: &Figure, (y0, y1): (f32, f32), dotted: bool) {
    let s = f.scale;
    let wall = Rect::new(f.cx - f.d + 2.0 * s, y0, (2.0 * f.d - 4.0 * s).max(s), y1 - y0);
    let (on, off) = if dotted { (6.0 * s, 4.0 * s) } else { (wall.h, 0.0) };
    let mut y = y0;
    while y < y1 && on > 0.0 {
        out.push(fill(Rect { y, h: on.min(y1 - y), ..wall }, 0.0, pal.sealed));
        y += on + off;
    }
}

/// What a row has beside the run of its threads.
fn sign(out: &mut Vec<Prim>, pal: &Palette, f: &Figure, r: &Row, m: f32, xs: &[f32], pale: &dyn Fn(Rgba) -> Rgba) {
    let (s, cx) = (f.scale, f.cx);
    let need = pale(pal.need);
    match r.shape {
        Shape::Part => {
            let (left, right) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
            let step = (if f.tight { 5.0 } else { 7.0 } * s).min(r.h / 4.0);
            for k in [-1.0, 0.0, 1.0] {
                out.push(fill(Rect::new(left, m + k * step - 0.55 * s, right - left, 1.1 * s), 0.0, pale(pal.text)));
            }
        }
        Shape::Concern(lane) => {
            let ink = f.lanes.get(lane as usize).map_or(0, |l| l.ink) as usize % SEATS;
            let color = pale(if f.blind { pal.text } else { pal.seats[ink] });
            // Of whole pixels, or light shows between the pieces.
            let (r, w) = (4.5 * s, (if f.tight { 2.0 * s } else { s / 2.0 }).round().max(1.0));
            let (x, n) = ((cx - r * 0.6).round(), (2.0 * r / w).round() as usize);
            for k in 0..n {
                let h = 2.0 * r * (1.0 - k as f32 / n as f32);
                out.push(fill(Rect::new(x + k as f32 * w, m - h / 2.0, w, h), 0.0, color));
            }
        }
        Shape::Open if !f.tight => {
            // The sign is 12 points high, and about half as wide.
            let label = Label { x: cx - 3.2 * s, y: m, text: "?".into(), font: Font::UiMedium, size: 12.0 * s, color: need, max_width: Some(12.0 * s) };
            out.push(Prim::Label(label));
        }
        Shape::Yours | Shape::Over(_) => {
            let (you, dot) = (pale(pal.you), if f.tight { 2.4 } else { 3.4 } * s);
            out.push(fill(Rect::new(f.edge, m - 1.2 * s, (cx - f.edge).max(0.0), 2.4 * s), 0.0, you));
            out.push(fill(Rect::new(cx - dot, m - dot, 2.0 * dot, 2.0 * dot), dot, you));
        }
        Shape::Shaken => {
            let k = if f.tight { 0.7 * s } else { s };
            out.push(fill(Rect::new(cx - 4.0 * k, m - 7.0 * k, 8.0 * k, 14.0 * k), 0.0, f.ground));
            let crack = [(0.0, -10.0), (4.0, -4.0), (-3.5, 0.0), (3.5, 4.0), (0.0, 10.0)];
            for pair in crack.windows(2) {
                let at = |(x, y): (f32, f32)| (cx + x * k, m + y * k);
                stroke(out, at(pair[0]), at(pair[1]), 1.7 * s, need);
            }
        }
        _ => {}
    }
}
