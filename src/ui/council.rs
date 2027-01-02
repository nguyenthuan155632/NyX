//! The surface of a Council: the seam between two panes at rest, compact, open
//! and over the whole tab. All of it is a function from a [`CouncilView`] to
//! what is drawn and what can be clicked. It is laid out when the contents, the
//! size or the scale change, and never else.
//!
//! Nothing here changes a Council. A click is a [`CouncilHit`], which
//! [`CouncilView::act_of`] makes a [`CouncilAct`] of, and the app carries that
//! out.

mod act;
mod approve;
mod cards;
pub mod colors;
mod detail;
mod evidence;
mod field;
mod head;
mod kept;
mod keys;
mod panels;
mod pen;
mod plan;
mod seam;
mod talk;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub use tests::{check, samples};
mod threads;
mod view;
mod wrap;

pub use act::*;
pub use evidence::OUTPUT;
pub use kept::Kept;
pub use keys::Keys;
pub use threads::{Lane, Shape};
pub use view::*;

use super::{Hit, Ui};
use crate::scene::{Measure, Prim, Rect};
use colors::Palette;
use kept::Sheets;
use pen::{Sheet, clipped, meet};
use wrap::Wraps;

/// From this width on the focused form has two parts beside each other, in
/// points.
const TWO: f32 = 860.0;
/// At its sides the surface can be dragged, this wide.
const EDGE: f32 = 4.0;

/// Where the pointer is. An act belongs to the layout it was laid out in: a
/// click that was aimed at other contents does nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CouncilHit {
    /// In the title bar.
    Chip,
    /// The seam at rest.
    Seam,
    /// The side of the surface, to drag it.
    Edge,
    /// The surface where there is nothing to click: no pane gets the click.
    Surface,
    /// `n` of the acts of the layout of `revision`.
    Button { revision: u64, n: u32 },
}

/// Draws the surface: at rest under what the panes show, else over the inner
/// edges of the panes. Gives back what it covers of them.
pub(super) fn draw(ui: &mut Ui, v: &CouncilView) -> Option<Rect> {
    if v.at.w <= 0.0 || v.at.h <= 0.0 {
        return None;
    }
    let (s, hair) = (ui.s, ui.hair);
    let sheets = v.kept.sheets(v, s, |wraps| lay(v, ui.m, wraps, s, hair));
    let rest = v.form == Form::Rest;
    let shown = shown(v, s);
    let inner = Rect { x: shown.x - v.at.x, y: shown.y - v.at.y, ..shown };
    ui.hits.push((shown, Hit::Council(if rest { CouncilHit::Seam } else { CouncilHit::Surface })));
    let hovered = match ui.hover {
        Hit::Council(CouncilHit::Button { revision, n }) if revision == v.revision => Some(n as usize),
        _ => None,
    };
    let out = if rest { &mut ui.under } else { &mut ui.over };
    let place = |p: &Prim| {
        let mut p = if v.motion.slide < 1.0 { uncovered(p.clone(), &inner, ui.m)? } else { p.clone() };
        match &mut p {
            Prim::Quad(q) => (q.rect.x, q.rect.y) = (q.rect.x + v.at.x, q.rect.y + v.at.y),
            Prim::Label(l) => (l.x, l.y) = (l.x + v.at.x, l.y + v.at.y),
        }
        Some(p)
    };
    out.extend(sheets.prims.iter().filter_map(place));
    for (r, n) in &sheets.hits {
        let Some(r) = meet(r, &inner) else { continue };
        let r = Rect { x: r.x + v.at.x, y: r.y + v.at.y, ..r };
        if hovered == Some(*n) && !rest {
            let light = Palette::of(v.light).text;
            out.push(Prim::Quad(crate::scene::Quad::fill(r, 6.0 * s, [light[0], light[1], light[2], 0.06])));
        }
        ui.hits.push((r, Hit::Council(CouncilHit::Button { revision: v.revision, n: *n as u32 })));
    }
    if matches!(v.form, Form::Compact | Form::Open) {
        let e = EDGE * s;
        let (a, b) = match v.lying {
            false => (Rect { w: e, ..shown }, Rect { x: shown.x + shown.w - e, w: e, ..shown }),
            true => (Rect { h: e, ..shown }, Rect { y: shown.y + shown.h - e, h: e, ..shown }),
        };
        ui.hits.extend([a, b].map(|r| (r, Hit::Council(CouncilHit::Edge))));
    }
    if let Some(r) = sheets.caret.filter(|_| v.motion.slide >= 1.0) {
        ui.caret = Some(Rect { x: r.x + v.at.x, y: r.y + v.at.y, ..r });
    }
    (!rest).then_some(shown)
}

/// How much of the surface is there while it slides, in its middle.
fn shown(v: &CouncilView, s: f32) -> Rect {
    let (t, r) = (v.motion.slide.clamp(0.0, 1.0), v.at);
    let part = |whole: f32| {
        let least = Form::Rest.width().unwrap_or(0.0) * s;
        (least + (whole - least) * t).min(whole)
    };
    match v.lying {
        _ if t >= 1.0 || v.form == Form::Rest => r,
        false => Rect { x: r.x + (r.w - part(r.w)) / 2.0, w: part(r.w), ..r },
        true => Rect { y: r.y + (r.h - part(r.h)) / 2.0, h: part(r.h), ..r },
    }
}

/// A piece as far as it is in `view`: text only if all of it is.
fn uncovered(p: Prim, view: &Rect, m: &mut dyn Measure) -> Option<Prim> {
    let p = clipped(p, 0.0, view)?;
    if let Prim::Label(l) = &p {
        let w = m.text_width(&l.text, l.font, l.size);
        return (l.x >= view.x && l.x + w <= view.x + view.w).then_some(p);
    }
    Some(p)
}

/// Lays out all of the surface, from its top left.
fn lay(v: &CouncilView, m: &mut dyn Measure, wraps: &mut Wraps, s: f32, hair: f32) -> Sheets {
    let pal = Palette::of(v.light);
    let mut sheet = Sheet { m, wraps, pal, s, hair, out: Vec::new(), hits: Vec::new(), acts: Vec::new(), caret: None, areas: Vec::new() };
    match v.form {
        Form::Rest => seam::rest(&mut sheet, v),
        Form::Compact => seam::compact(&mut sheet, v),
        Form::Open | Form::Focused => open(&mut sheet, v),
    }
    Sheets { prims: sheet.out, hits: sheet.hits, acts: sheet.acts, caret: sheet.caret, areas: sheet.areas }
}

/// The ground of the surface, with its edges.
fn ground(sheet: &mut Sheet, w: f32, h: f32) {
    let (hair, pal) = (sheet.hair, sheet.pal);
    sheet.quad(Rect::new(0.0, 0.0, w, h), 0.0, pal.surface);
    for edge in [Rect::new(0.0, 0.0, hair, h), Rect::new(w - hair, 0.0, hair, h)] {
        sheet.quad(edge, 0.0, pal.hair);
    }
}

fn open(sheet: &mut Sheet, v: &CouncilView) {
    let (w, h, s) = (v.at.w, v.at.h, sheet.s);
    ground(sheet, w, h);
    let top = (head::HEIGHT * s).min(h);
    if h >= head::HEIGHT * s {
        head::draw(sheet, v, w);
    }
    if let Some(panel) = &v.panel {
        sheet.scroll(Area::Panel, Rect::new(0.0, top, w, h - top), v.scrolled(Area::Panel), |p| panels::draw(p, v, panel));
        return;
    }
    // What is said, and the field, take at most half of it each.
    let said = Rect::new(0.0, top, w, (h - top) * 0.5);
    let top = sheet.scroll(Area::Said, said, v.scrolled(Area::Said), |p| {
        if let Some(b) = v.head.branch.as_ref().filter(|b| b.open) {
            head::branches(p, b);
        }
        cards::boundary(p, v);
        v.notices.iter().for_each(|n| cards::notice(p, n));
        if let Some(n) = &v.needs {
            cards::need(p, n, v.more);
        }
    });
    let mut end = h;
    if let Some(r) = &v.replay {
        end = sheet.foot(Rect::new(0.0, top, w, end - top), |p| head::replay(p, v, r));
    }
    let two = v.form == Form::Focused && w >= TWO * s;
    let view = v.head.view;
    let inside = v.topic.as_ref().filter(|_| view == View::Plan && (v.inside || two));
    let (left, right) = if two { (w * 0.56, w * 0.44) } else { (w, 0.0) };
    if two {
        plan_part(sheet, v, Rect::new(0.0, top, left, end - top), true);
        let (hair, color) = (sheet.hair, sheet.pal.hair);
        sheet.quad(Rect::new(left, top, hair, end - top), 0.0, color);
    } else if view == View::Plan && inside.is_none() {
        plan_part(sheet, v, Rect::new(0.0, top, w, end - top), false);
        return;
    }
    // The one part, or the right one of two.
    let (x, w) = if two { (left + sheet.hair, right - sheet.hair) } else { (0.0, w) };
    let whole = Rect::new(x, top, w, end - top);
    let writes = v.replay.is_none() && (view == View::Talk || inside.is_some());
    let foot = Rect { y: top + whole.h * 0.4, h: whole.h * 0.6, ..whole };
    let end = if writes { sheet.foot(foot, |p| talk::foot(p, v)) } else { end };
    let part = Rect { h: (end - top).max(0.0), ..whole };
    match (view, inside) {
        (View::Talk, _) => sheet.scroll(Area::Talk, part, v.scrolled(Area::Talk), |p| talk::draw(p, v)),
        (View::Evidence, _) => sheet.scroll(Area::Evidence, part, v.scrolled(Area::Evidence), |p| evidence::draw(p, v)),
        (View::Plan, Some(t)) => sheet.scroll(Area::Point, part, v.scrolled(Area::Point), |p| detail::draw(p, v, t, !two)),
        (View::Plan, None) => sheet.scroll(Area::Point, part, 0.0, |p| cards::empty(p, "No point is chosen.", "Choose one to see what each says of it.")),
    };
}

fn plan_part(sheet: &mut Sheet, v: &CouncilView, r: Rect, wide: bool) {
    sheet.scroll(Area::Plan, r, v.scrolled(Area::Plan), |p| {
        if wide {
            plan::title(p, v);
        }
        plan::draw(p, v, wide);
    });
}
