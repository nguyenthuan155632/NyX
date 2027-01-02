//! The seam between two panes: at rest the figure alone, compact with titles.

use super::act::CouncilAct;
use super::colors::Ink;
use super::pen::{BODY, Pen, SMALL, Sheet, TARGET};
use super::threads::{Figure, Lane, Row, Shape, threads};
use super::view::{Approved, Area, CouncilView, Form, RowView};
use super::wrap::Span;
use crate::scene::{Prim, Rect};

/// Rows closer than this are drawn as groups, in points.
const LEAST: f32 = 8.0;

/// The lanes of a view.
pub fn lanes(v: &CouncilView) -> Vec<Lane> {
    v.lanes.iter().map(|l| l.lane).collect()
}

/// The figure for a view: what is not the same in every size is given.
pub fn figure<'a>(sheet: &Sheet, v: &CouncilView, lanes: &'a [Lane], (cx, d, edge): (f32, f32, f32)) -> Figure<'a> {
    let pal = sheet.pal;
    Figure {
        lanes,
        cx,
        d,
        edge,
        scale: sheet.s,
        tight: false,
        blind: v.head.blind,
        paused: v.head.paused,
        past: v.head.past,
        ground: pal.surface,
        meets: None,
    }
}

/// How the threads run while there is no point.
pub fn bare(v: &CouncilView) -> Shape {
    match v.head.sealed {
        true => Shape::Sealed(v.head.dotted),
        false => Shape::Talk,
    }
}

/// The rows of the seam at rest, over `h` pixels, and which rows of the view
/// each stands for.
pub fn groups(v: &CouncilView, h: f32, s: f32) -> Vec<(Row, std::ops::Range<usize>)> {
    if v.rows.is_empty() || v.head.sealed {
        return vec![(Row { shape: bare(v), y: 0.0, h, ..Row::default() }, 0..0)];
    }
    let n = v.rows.len();
    let most = ((h / (LEAST * s)) as usize).clamp(1, n);
    let each = h / most as f32;
    (0..most)
        .map(|g| {
            let range = g * n / most..(g + 1) * n / most;
            let worst = v.rows[range.clone()].iter().max_by_key(|r| (r.needs_you, r.shape.weight())).expect("a group has a row");
            (Row { shape: worst.shape, sides: worst.sides, y: g as f32 * each, h: each }, range)
        })
        .collect()
}

pub fn rest(sheet: &mut Sheet, v: &CouncilView) {
    let (s, hair, pal) = (sheet.s, sheet.hair, sheet.pal);
    // It is laid out upright, and turned when the panes are above each other.
    let (w, h) = if v.lying { (v.at.h, v.at.w) } else { (v.at.w, v.at.h) };
    sheet.quad(Rect::new(0.0, 0.0, w, h), 0.0, pal.surface);
    sheet.quad(Rect::new(0.0, 0.0, hair, h), 0.0, pal.hair);
    sheet.quad(Rect::new(w - hair, 0.0, hair, h), 0.0, pal.hair);
    let (groups, lanes) = (groups(v, h, s), lanes(v));
    let rows: Vec<Row> = groups.iter().map(|(r, _)| *r).collect();
    let meets = v.motion.meets.and_then(|(row, t)| Some((groups.iter().position(|(_, of)| of.contains(&row))?, t)));
    let f = Figure { tight: true, meets, ..figure(sheet, v, &lanes, (6.0 * s, 4.4 * s, hair)) };
    threads(&mut sheet.out, pal, &f, &rows);
    for (row, of) in &groups {
        let Some(r) = v.rows[of.clone()].iter().find(|r| r.needs_you) else { continue };
        let (mark, m) = ((10.0 * s).min(row.h), row.y + row.h / 2.0);
        sheet.quad(Rect::new(w - 3.5 * s, m - mark / 2.0, 3.0 * s, mark), 1.5 * s, pal.need);
        let target = (TARGET * s).max(row.h.min(40.0 * s)).min(h);
        let y = (m - target / 2.0).clamp(0.0, h - target);
        sheet.hit(Rect::new(0.0, y, w, target), CouncilAct::OpenAt(r.id.clone()));
    }
    // Something waits that is no point of the plan: the mark is at the top.
    if v.head.needs_you && !v.rows.iter().any(|r| r.needs_you) {
        sheet.quad(Rect::new(w - 3.5 * s, 4.0 * s, 3.0 * s, (10.0 * s).min(h)), 1.5 * s, pal.need);
        sheet.hit(Rect::new(0.0, 0.0, w, (TARGET * s).min(h)), CouncilAct::Open);
    }
    if v.lying {
        for p in &mut sheet.out {
            if let Prim::Quad(q) = p {
                q.rect = turned(&q.rect);
            }
        }
        sheet.hits.iter_mut().for_each(|(r, _)| *r = turned(r));
    }
}

fn turned(r: &Rect) -> Rect {
    Rect::new(r.y, r.x, r.h, r.w)
}

pub fn compact(sheet: &mut Sheet, v: &CouncilView) {
    let (s, pal) = (sheet.s, sheet.pal);
    let (w, h) = (v.at.w, v.at.h);
    super::ground(sheet, w, h);
    let mut pen = Pen { x: 0.0, y: 0.0, w, sheet };
    pen.gap(8.0);
    pen.within(12.0, 10.0, |p| p.strong(&v.head.word, 12.0, v.head.ink));
    pen.gap(6.0);
    pen.rule();
    let top = pen.y;
    let end = match (v.head.needs_you, v.head.says.is_empty()) {
        (true, false) => sheet.foot(Rect::new(0.0, top, w, (h - top).max(0.0)), |p| {
            let from = p.y;
            p.rule();
            p.gap(7.0);
            p.within(12.0, 10.0, |p| p.text(&[Span::new(&v.head.says, Ink::Need).bold()], 12.0, 3));
            p.gap(8.0);
            p.sheet.hit(Rect::new(p.x, from, p.w, p.y - from), CouncilAct::Open);
        }),
        _ => h,
    };
    let view = Rect::new(0.0, top, w, (end - top).max(0.0));
    if v.rows.is_empty() || v.head.sealed {
        // What each does, as there is nothing else to tell.
        let lanes = lanes(v);
        let f = figure(sheet, v, &lanes, (22.0 * s, 11.0 * s, 0.0));
        threads(&mut sheet.out, pal, &f, &[Row { shape: bare(v), y: view.y, h: view.h, ..Row::default() }]);
        sheet.scroll(Area::Plan, view, v.scrolled(Area::Plan), |p| {
            p.gap(12.0);
            p.within(44.0, 8.0, |p| {
                for n in 0..v.lanes.len() {
                    super::cards::lane(p, v, n);
                    p.gap(12.0);
                }
            });
        });
        return;
    }
    sheet.scroll(Area::Plan, view, v.scrolled(Area::Plan), |p| rows(p, v, (22.0, 11.0), 44.0, &mut |_, _| {}));
}

/// The rows of a plan with the figure at their left: `figure` is its middle
/// and how far the threads part, `left` where the text begins. `more` lays out
/// what a row has under its words.
pub fn rows(p: &mut Pen, v: &CouncilView, (cx, d): (f32, f32), left: f32, more: &mut dyn FnMut(&mut Pen, &RowView)) {
    let (s, pal) = (p.s(), p.sheet.pal);
    let (mut figure_rows, at) = (Vec::new(), p.sheet.out.len());
    for r in &v.rows {
        let top = p.y;
        p.gap(9.0);
        p.within(left, 10.0, |p| {
            p.text(&[Span::new(&r.title, Ink::Text).bold()], BODY, 3);
            words(p, r);
            more(p, r);
        });
        p.gap(9.0);
        p.y = p.y.max(top + if v.form == Form::Compact { 58.0 } else { 46.0 } * s);
        let area = Rect::new(p.x, top, p.w, p.y - top);
        if r.selected {
            let radius = 8.0 * s;
            let under = Rect::new(area.x + 4.0 * s, area.y + 2.0 * s, area.w - 8.0 * s, area.h - 4.0 * s);
            p.sheet.out.insert(at, Prim::Quad(crate::scene::Quad::fill(under, radius, pal.lift)));
        }
        let act = if r.folded > 0 { CouncilAct::Unfold } else { CouncilAct::Select(r.id.clone()) };
        p.sheet.hit(area, act);
        figure_rows.push(Row { shape: r.shape, sides: r.sides, y: top, h: p.y - top });
    }
    let lanes = lanes(v);
    let f = Figure { meets: v.motion.meets, ..figure(p.sheet, v, &lanes, (p.x + cx * s, d * s, p.x)) };
    threads(&mut p.sheet.out, pal, &f, &figure_rows);
}

/// The sign and the word of a row, and what the approval says of it.
fn words(p: &mut Pen, r: &RowView) {
    let ink = if r.needs_you { Ink::Need } else { Ink::Dim };
    let mut spans = vec![Span::new(&r.words, ink)];
    let (text, ink) = match r.approved {
        Approved::None => ("", Ink::Dim),
        Approved::Yes => ("  ✓ approved", Ink::You),
        Approved::Changed => ("  changed", Ink::Need),
        Approved::Waits => ("  waits", Ink::Dim),
    };
    if !text.is_empty() {
        spans.push(Span::new(text, ink));
    }
    p.text(&spans, SMALL, 3);
}
