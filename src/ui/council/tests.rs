//! The surface of a Council without a GPU: every state in every form, at
//! several widths, in both themes.

mod chip;
mod contrast;
mod keys;
mod layout;
mod samples;
mod states;
mod threads;

pub use samples::{Sample, all as samples, rich};

use super::*;
use crate::scene::{FakeMeasure, Label, Quad};
use crate::ui::{Layout, StatusInfo, TabInfo, UiState, build};

/// A window with nothing else in it.
fn window<'a>((w, h): (f32, f32), s: f32, tabs: &'a [TabInfo], status: &'a StatusInfo, v: Option<&'a CouncilView>) -> UiState<'a> {
    UiState {
        width: w * s,
        height: h * s,
        scale: s,
        window_focused: true,
        tabs,
        status,
        panes: &[],
        finder: None,
        history: None,
        glass: None,
        find: None,
        workers: None,
        phone: None,
        watermark: false,
        sidebar: None,
        git: None,
        hover: Hit::None,
        tab_scroll: 0,
        reveal_active: true,
        recent: Default::default(),
        web: Some(false),
        review: None,
        popup: None,
        tip: None,
        pilot: None,
        found: None,
        council: v,
    }
}

/// `v` at `at`, in points, in a window of 1440 by 900.
fn drawn(v: &mut CouncilView, at: Rect, s: f32) -> Layout {
    v.at = Rect::new(at.x * s, at.y * s, at.w * s, at.h * s);
    let status = StatusInfo::default();
    build(&window((1440.0, 900.0), s, &[], &status, Some(v)), &mut FakeMeasure)
}

fn labels(prims: &[Prim]) -> Vec<&Label> {
    prims.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l) } else { None }).collect()
}

fn quads(prims: &[Prim]) -> Vec<&Quad> {
    prims.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None }).collect()
}

/// Where a line of text is, from the top of its letters to their foot.
fn place(l: &Label) -> Rect {
    let w = FakeMeasure.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
    Rect::new(l.x, l.y - l.size * 0.5, w, l.size)
}

/// All text of the surface.
fn says(l: &Layout) -> String {
    labels(&l.over).iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")
}

fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x + 0.5 < b.x + b.w && b.x + 0.5 < a.x + a.w && a.y + 0.5 < b.y + b.h && b.y + 0.5 < a.y + a.h
}

/// What is wrong with a layout: something outside the surface, a text over
/// another, one that leaves its box, a place that is too small to click.
fn problems(v: &CouncilView, l: &Layout, s: f32) -> Vec<String> {
    let mut bad = Vec::new();
    let (at, slack) = (v.at, 1.0);
    let inside = |r: &Rect| r.x >= at.x - slack && r.y >= at.y - slack && r.x + r.w <= at.x + at.w + slack && r.y + r.h <= at.y + at.h + slack;
    let prims = if v.form == Form::Rest { &l.under } else { &l.over };
    let of_it = |r: &Rect| r.y >= crate::ui::TITLE_H * s && r.y < (900.0 - crate::ui::STATUS_H) * s;
    let texts: Vec<(&Label, Rect)> = labels(prims).into_iter().map(|l| (l, place(l))).filter(|(_, r)| of_it(r)).collect();
    for (n, (l, r)) in texts.iter().enumerate() {
        if !inside(r) {
            bad.push(format!("{:?} is outside: {r:?} of {at:?}", l.text));
        }
        for (o, other) in &texts[n + 1..] {
            if overlap(r, other) {
                bad.push(format!("{:?} is over {:?}", l.text, o.text));
            }
        }
        // A filled box that a text begins in has all of it.
        for q in quads(prims).iter().filter(|q| q.rect.h > l.size && q.rect.w > 20.0 * s && q.rect.contains(r.x + 1.0, l.y)) {
            if r.x + r.w > q.rect.x + q.rect.w + slack {
                bad.push(format!("{:?} leaves its box: {r:?} of {:?}", l.text, q.rect));
            }
        }
    }
    for q in quads(prims).iter().filter(|q| of_it(&q.rect)) {
        let r = &q.rect;
        if ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) || r.w < 0.0 || r.h < 0.0 || !inside(r) {
            bad.push(format!("a box is outside: {r:?} of {at:?}"));
        }
    }
    for (r, h) in l.hits.iter().filter(|(_, h)| matches!(h, Hit::Council(h) if *h != CouncilHit::Chip)) {
        if !inside(r) || r.w <= 0.0 || r.h <= 0.0 {
            bad.push(format!("{h:?} is outside: {r:?}"));
        }
    }
    bad
}

/// Draws `v` at several sizes and fails at the first that is not whole.
pub fn check(mut v: CouncilView, name: &str) {
    for (form, w, h) in [(Form::Rest, 14.0, 700.0), (Form::Compact, 176.0, 700.0), (Form::Open, 520.0, 800.0), (Form::Open, 360.0, 400.0), (Form::Focused, 1400.0, 800.0)] {
        v.form = form;
        v.kept = Kept::default();
        let l = drawn(&mut v, Rect::new(0.0, 46.0, w, h), 2.0);
        let bad = problems(&v, &l, 2.0);
        assert!(bad.is_empty(), "{name} {form:?} {w}x{h}: {:#?}", &bad[..bad.len().min(6)]);
    }
}

/// The place of an act in the layout.
fn at(l: &Layout, v: &CouncilView, act: &CouncilAct) -> Option<Rect> {
    l.hits.iter().find(|(_, h)| matches!(h, Hit::Council(h @ CouncilHit::Button { .. }) if v.act_of(*h).as_ref() == Some(act))).map(|(r, _)| *r)
}

/// The act under a point.
fn pressed(l: &Layout, v: &CouncilView, r: Rect) -> Option<CouncilAct> {
    match l.hit(r.x + r.w / 2.0, r.y + r.h / 2.0) {
        Hit::Council(h) => v.act_of(h),
        _ => None,
    }
}
