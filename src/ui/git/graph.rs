//! The commit graph of the Commits screen, drawn with quads: straight
//! lanes, 45° joins that turn vertical, a dot per commit, a square per
//! merge, a ring for HEAD. The renderer has no lines and no rotated quads,
//! so a diagonal is a row of small round dots close enough to read as a
//! stroke, as the icons' slanted strokes are (`widgets::icon`).
//!
//! Lanes and edges come from `nyx_git::Graph`; each row draws its commit
//! and the edges from its centre down to the next row's centre, so a row
//! cut by the list's edge is cut with it (`clip`).

use super::widgets::{AMBER, BLUE, DIM_RAISED, MINT, ORANGE, PURPLE, SURFACE_1, WINDOW};
use crate::scene::{Quad, Rect, Rgba};

/// Between two lanes, in points.
pub const LANE_W: f32 = 18.0;
/// The first lane's centre, from the row's left edge.
pub const LANE_X: f32 = 20.0;
/// Room right of the last lane.
pub const LANE_END: f32 = 12.0;
/// A lane's stroke.
pub const STROKE: f32 = 2.0;
/// A commit's dot (a disc), HEAD's ring and a merge's square, outside to
/// outside: the mockup's `r=4`, `r=5.5` stroked 2.5, and 10 stroked 2.
pub const DOT: f32 = 8.0;
pub const RING: f32 = 13.5;
pub const RING_W: f32 = 2.5;
pub const SQUARE: f32 = 12.0;

/// The lanes' colours. A line keeps its colour id while it runs; the
/// screen maps the ids here: the current branch's line mint, `main`'s
/// blue, the rest in turn from the others.
pub const PALETTE: [Rgba; 6] = [MINT, BLUE, PURPLE, ORANGE, AMBER, DIM_RAISED];
pub const HEAD_COLOR: usize = 0;
pub const MAIN_COLOR: usize = 1;

/// The palette index of colour id `id`, given the ids of the current
/// branch's line and `main`'s (`main` wins when they are one line).
pub fn palette(id: usize, head: Option<usize>, main: Option<usize>) -> usize {
    if main == Some(id) {
        MAIN_COLOR
    } else if head == Some(id) {
        HEAD_COLOR
    } else {
        2 + id % (PALETTE.len() - 2)
    }
}

/// One row of the graph as drawn: palette indices, not colour ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GraphCell {
    pub lane: usize,
    pub color: usize,
    /// More than one parent: a square.
    pub merge: bool,
    /// HEAD: a ring.
    pub head: bool,
    /// To the next row: from lane, to lane, colour.
    pub edges: Vec<(usize, usize, usize)>,
}

/// The graph column's width for `lanes` lanes (none without lanes).
pub fn width(lanes: usize) -> f32 {
    if lanes == 0 { 0.0 } else { LANE_X + LANE_W * (lanes - 1) as f32 + LANE_END }
}

/// Most lanes that fit in `room` points.
pub fn lanes_in(room: f32) -> usize {
    if room < LANE_X + LANE_END { 0 } else { 1 + ((room - LANE_X - LANE_END) / LANE_W).floor() as usize }
}

/// The centre of `lane`, in pixels, for a row starting at `x0`.
pub fn lane_x(x0: f32, lane: usize, s: f32) -> f32 {
    x0 + (LANE_X + LANE_W * lane as f32) * s
}

fn disc(out: &mut Vec<Quad>, cx: f32, cy: f32, d: f32, c: Rgba) {
    out.push(Quad::fill(Rect::new(cx - d / 2.0, cy - d / 2.0, d, d), d / 2.0, c));
}

/// The quads of an edge from lane `from` at the row centre `cy` to lane
/// `to` at the next row's centre, `pitch` pixels lower; `lanes` past the
/// column's room are left out. Straight: one rect. A join: a 45° run of
/// dots from `cy` until it is over `to`, then straight down (a join wider
/// than a row is steeper than 45°, all diagonal).
pub fn edge(out: &mut Vec<Quad>, x0: f32, cy: f32, pitch: f32, (from, to): (usize, usize), c: Rgba, s: f32) {
    let w = STROKE * s;
    let (xa, xb) = (lane_x(x0, from, s), lane_x(x0, to, s));
    if from == to {
        out.push(Quad::fill(Rect::new(xa - w / 2.0, cy, w, pitch), 0.0, c));
        return;
    }
    let dy = (xb - xa).abs().min(pitch);
    let len = ((xb - xa).powi(2) + dy * dy).sqrt();
    let steps = (len / (w * 0.5)).ceil().max(1.0) as usize;
    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        disc(out, xa + (xb - xa) * t, cy + dy * t, w, c);
    }
    if dy < pitch {
        out.push(Quad::fill(Rect::new(xb - w / 2.0, cy + dy, w, pitch - dy), 0.0, c));
    }
}

/// The commit on `lane` at `cy`: a disc, HEAD's ring on the window's
/// colour, or a merge's square on the panel's.
pub fn node(out: &mut Vec<Quad>, x0: f32, cy: f32, cell: &GraphCell, c: Rgba, s: f32) {
    let cx = lane_x(x0, cell.lane, s);
    if cell.merge {
        let d = SQUARE * s;
        out.push(Quad { rect: Rect::new(cx - d / 2.0, cy - d / 2.0, d, d), radius: 3.0 * s, fill: SURFACE_1, border: c, border_width: STROKE * s });
    } else if cell.head {
        let d = RING * s;
        out.push(Quad { rect: Rect::new(cx - d / 2.0, cy - d / 2.0, d, d), radius: d / 2.0, fill: WINDOW, border: c, border_width: RING_W * s });
    } else {
        disc(out, cx, cy, DOT * s, c);
    }
}

/// Everything of `cell` for a row whose left edge is `x0` and centre `cy`,
/// edges down to the next centre `pitch` lower; only the first `lanes`
/// lanes are drawn. Edges first, so the commit sits on its lines.
pub fn cell(cell: &GraphCell, x0: f32, cy: f32, pitch: f32, lanes: usize, s: f32) -> Vec<Quad> {
    let mut out = Vec::new();
    for &(from, to, color) in &cell.edges {
        if from < lanes && to < lanes {
            edge(&mut out, x0, cy, pitch, (from, to), PALETTE[color % PALETTE.len()], s);
        }
    }
    if cell.lane < lanes {
        node(&mut out, x0, cy, cell, PALETTE[cell.color % PALETTE.len()], s);
    }
    out
}

/// `q` cut to the band from `lo` to `hi` (pixels): a plain rect is cut,
/// a rounded or bordered one is kept only whole.
pub fn clip(q: Quad, lo: f32, hi: f32) -> Option<Quad> {
    let (top, bottom) = (q.rect.y, q.rect.y + q.rect.h);
    if top >= lo - 0.01 && bottom <= hi + 0.01 {
        return Some(q);
    }
    if q.radius > 0.0 || q.border_width > 0.0 {
        return None;
    }
    let (a, b) = (top.max(lo), bottom.min(hi));
    (b > a).then_some(Quad { rect: Rect { y: a, h: b - a, ..q.rect }, ..q })
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: f32 = 2.0;
    const PITCH: f32 = 28.0 * S;

    fn edge_quads(from: usize, to: usize) -> Vec<Quad> {
        let mut out = Vec::new();
        edge(&mut out, 0.0, 100.0, PITCH, (from, to), MINT, S);
        out
    }

    #[test]
    fn a_straight_lane_is_one_rect_from_centre_to_centre() {
        let q = edge_quads(1, 1);
        assert_eq!(q.len(), 1);
        let r = q[0].rect;
        assert_eq!((r.x, r.y, r.w, r.h), (lane_x(0.0, 1, S) - STROKE * S / 2.0, 100.0, STROKE * S, PITCH));
        assert_eq!(q[0].radius, 0.0);
    }

    /// A join to the next lane: 45° dots from the centre until over the
    /// lane, then a rect down to the next centre.
    #[test]
    fn a_join_turns_vertical() {
        let q = edge_quads(0, 1);
        let (dots, rects): (Vec<&Quad>, Vec<&Quad>) = q.iter().partition(|q| q.radius > 0.0);
        assert!(dots.len() > 10, "{} dots", dots.len());
        let (x0, x1) = (lane_x(0.0, 0, S), lane_x(0.0, 1, S));
        let dx = x1 - x0;
        for d in &dots {
            let (cx, cy) = (d.rect.x + d.rect.w / 2.0, d.rect.y + d.rect.h / 2.0);
            assert!((cx - x0 - (cy - 100.0)).abs() < 0.01, "45°: ({cx}, {cy})");
            assert!(cy >= 100.0 - 0.01 && cy <= 100.0 + dx + 0.01);
        }
        // Close enough to read as a stroke.
        let gap = (dots[1].rect.x - dots[0].rect.x).hypot(dots[1].rect.y - dots[0].rect.y);
        assert!(gap <= STROKE * S * 0.5 + 0.01);
        assert_eq!(rects.len(), 1);
        let r = rects[0].rect;
        assert_eq!((r.x + r.w / 2.0, r.y, r.y + r.h), (x1, 100.0 + dx, 100.0 + PITCH));
        // Leftwards the same, mirrored; a join of three lanes is wider than
        // a row: all diagonal, no rect.
        let back = edge_quads(1, 0);
        assert_eq!(back.iter().filter(|q| q.radius == 0.0).count(), 1);
        assert!(edge_quads(0, 3).iter().all(|q| q.radius > 0.0));
        let far = edge_quads(0, 3);
        let last = far.last().unwrap().rect;
        assert!((last.y + last.h / 2.0 - (100.0 + PITCH)).abs() < 0.01, "ends on the next centre");
    }

    #[test]
    fn commits_are_discs_merges_squares_head_a_ring() {
        let mut c = GraphCell { lane: 2, color: 0, ..GraphCell::default() };
        let mut out = Vec::new();
        node(&mut out, 10.0, 50.0, &c, BLUE, S);
        let q = out.pop().unwrap();
        assert_eq!((q.rect.w, q.radius, q.fill, q.border_width), (DOT * S, DOT * S / 2.0, BLUE, 0.0));
        assert_eq!(q.rect.x + q.rect.w / 2.0, lane_x(10.0, 2, S));
        c.merge = true;
        node(&mut out, 10.0, 50.0, &c, BLUE, S);
        let q = out.pop().unwrap();
        assert_eq!((q.rect.w, q.rect.h, q.fill, q.border), (SQUARE * S, SQUARE * S, SURFACE_1, BLUE));
        assert!(q.radius < q.rect.w / 2.0, "a square, not a disc");
        c.merge = false;
        c.head = true;
        node(&mut out, 10.0, 50.0, &c, BLUE, S);
        let q = out.pop().unwrap();
        assert_eq!((q.fill, q.border, q.border_width), (WINDOW, BLUE, RING_W * S));
    }

    /// Edges come before the commit (it sits on top), and lanes past the
    /// room are left out.
    #[test]
    fn a_cell_draws_its_edges_then_its_commit() {
        let c = GraphCell { lane: 0, color: 0, merge: true, head: false, edges: vec![(0, 0, 0), (0, 1, 2), (3, 3, 3)] };
        let q = cell(&c, 0.0, 0.0, PITCH, 2, S);
        let last = q.last().unwrap();
        assert_eq!(last.border, MINT, "the merge square is last");
        assert!(q.iter().all(|q| q.rect.x < lane_x(0.0, 2, S)), "lane 3 is past the room");
        assert!(q.iter().any(|q| q.fill == PURPLE), "the second parent's colour");
        assert_eq!(width(2), 50.0, "the mockup's column for two lanes");
        assert_eq!(width(0), 0.0);
        assert_eq!(lanes_in(50.0), 2);
        assert_eq!(lanes_in(20.0), 0);
    }

    #[test]
    fn palette_ids() {
        assert_eq!(palette(4, Some(4), Some(0)), HEAD_COLOR);
        assert_eq!(palette(0, Some(4), Some(0)), MAIN_COLOR);
        assert_eq!(palette(3, Some(3), Some(3)), MAIN_COLOR, "on main, main's blue");
        let others: Vec<usize> = (5..13).map(|i| palette(i, Some(4), Some(0))).collect();
        assert!(others.iter().all(|&p| p >= 2 && p < PALETTE.len()));
    }

    #[test]
    fn clipping_cuts_rects_and_drops_dots() {
        let r = Quad::fill(Rect::new(0.0, 0.0, 4.0, 100.0), 0.0, MINT);
        assert_eq!(clip(r.clone(), 20.0, 60.0).map(|q| (q.rect.y, q.rect.h)), Some((20.0, 40.0)));
        assert!(clip(r, 200.0, 300.0).is_none());
        let dot = Quad::fill(Rect::new(0.0, 18.0, 4.0, 4.0), 2.0, MINT);
        assert!(clip(dot.clone(), 20.0, 60.0).is_none(), "a dot cut by the edge goes");
        assert!(clip(dot, 0.0, 60.0).is_some());
    }
}
