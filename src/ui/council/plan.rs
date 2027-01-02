//! The plan: its rows with the figure beside them, and while there is none yet,
//! what each thinks by itself.

use super::act::{CouncilAct, PanelId, View};
use super::cards;
use super::colors::Ink;
use super::pen::{BODY, HEAD, Pen, SMALL, TARGET, TITLE};
use super::seam::{bare, figure, lanes, rows};
use super::threads::{Row, threads};
use super::view::{CouncilView, RowView};
use super::wrap::Span;
use crate::scene::Rect;

/// Where the figure is, and the text beside it, in points.
const FIGURE: (f32, f32) = (28.0, 13.0);
const TEXT: f32 = 58.0;
const WIDE_FIGURE: (f32, f32) = (48.0, 26.0);
const WIDE_TEXT: f32 = 96.0;

pub fn draw(p: &mut Pen, v: &CouncilView, wide: bool) {
    objective(p, v);
    if !v.proposals.is_empty() {
        return proposals(p, v);
    }
    if v.rows.is_empty() || v.head.sealed {
        return waiting(p, v);
    }
    p.gap(6.0);
    if v.rows.iter().all(|r| r.shape == super::threads::Shape::Agree) {
        p.within(20.0, 20.0, |p| {
            p.gap(4.0);
            p.strong(&all_agree(v), BODY, Ink::Text);
            p.para("That may be a reason to ask once more, sealed: two that agree on everything may have missed the same thing.", SMALL, Ink::Dim);
            p.gap(6.0);
        });
    }
    let (at, left) = if wide { (WIDE_FIGURE, WIDE_TEXT) } else { (FIGURE, TEXT) };
    rows(p, v, at, left, &mut |p, r| if wide { texts(p, v, r) });
    if !v.head.past {
        p.within(left, 20.0, |p| p.link("See what you approve", CouncilAct::Panel(PanelId::Approve)));
    }
    p.gap(10.0);
}

/// What should come out of it. A click changes it.
fn objective(p: &mut Pen, v: &CouncilView) {
    if v.head.objective.is_empty() {
        return;
    }
    p.gap(4.0);
    let (x, top, w) = (p.x, p.y, p.w);
    p.gap(6.0);
    p.within(20.0, 20.0, |p| p.text(&[Span::new("For ", Ink::Dim), Span::new(&v.head.objective, Ink::Text)], 12.5, 2));
    p.gap(6.0);
    let least = TARGET * p.s();
    p.y = p.y.max(top + least);
    if !v.head.past {
        p.sheet.hit(Rect::new(x, top, w, p.y - top), CouncilAct::Panel(PanelId::Objective));
    }
}

fn all_agree(v: &CouncilView) -> String {
    match v.rows.iter().map(|r| r.folded.max(1)).sum::<usize>() {
        1 => "They agree on the one point there is.".into(),
        n => format!("They agree on all {n} points."),
    }
}

/// The wording, and what each says itself where they differ.
fn texts(p: &mut Pen, v: &CouncilView, r: &RowView) {
    if let Some(text) = &r.text {
        p.gap(3.0);
        p.text(&[Span::new(text, Ink::Text)], 12.5, 6);
    }
    if r.own.iter().all(Option::is_none) {
        return;
    }
    p.gap(5.0);
    p.columns(&vec![1.0; r.own.len()], |n, p| {
        let (name, ink) = v.who(n);
        p.strong(name, SMALL, ink);
        match &r.own[n] {
            Some((text, about)) => {
                p.text(&[Span::new(text, Ink::Text)], 12.5, 8);
                if !about.is_empty() {
                    p.para(about, SMALL, Ink::Dim);
                }
            }
            None => p.para("has nothing on this", 12.5, Ink::Dim),
        }
    });
}

/// No point yet: what each does.
fn waiting(p: &mut Pen, v: &CouncilView) {
    let (s, pal, top) = (p.s(), p.sheet.pal, p.y);
    p.gap(18.0);
    p.within(TEXT, 20.0, |p| {
        for n in 0..v.lanes.len() {
            cards::lane(p, v, n);
            p.gap(14.0);
        }
        if !v.head.sealed {
            p.gap(6.0);
            p.strong("There is no plan yet.", BODY, Ink::Text);
            p.para("It begins when you make a point of something that was said.", BODY, Ink::Dim);
        }
    });
    p.gap(18.0);
    let lanes = lanes(v);
    let f = figure(p.sheet, v, &lanes, (p.x + FIGURE.0 * s, FIGURE.1 * s, p.x));
    let row = Row { shape: bare(v), y: top, h: p.y - top, ..Row::default() };
    threads(&mut p.sheet.out, pal, &f, &[row]);
}

/// Just opened: both proposals, which came from their sides to the middle.
fn proposals(p: &mut Pen, v: &CouncilView) {
    let come = 12.0 * v.motion.reveal;
    p.gap(16.0);
    p.within(20.0, 20.0, |p| {
        let n = v.proposals.len();
        p.columns(&vec![1.0; n], |i, p| {
            let side = if n < 2 { 0.0 } else { 1.0 - 2.0 * i as f32 / (n - 1) as f32 };
            let pr = &v.proposals[i];
            // Inside its column, which is narrower by as much.
            let room = 6.0 * p.s();
            p.x += room + side * come * p.s() * 0.5;
            p.w -= 2.0 * room;
            let (name, ink) = v.who(pr.lane);
            p.strong(name, TITLE, ink);
            if !pr.knew.is_empty() {
                p.para(&pr.knew, SMALL, Ink::Dim);
            }
            p.gap(4.0);
            p.para(&pr.summary, BODY, Ink::Text);
            for (topic, text) in &pr.claims {
                p.gap(9.0);
                p.strong(topic, 12.5, Ink::Text);
                p.para(text, 12.5, Ink::Dim);
            }
        });
        p.gap(16.0);
        p.para("They compare the two now.", BODY, Ink::Dim);
    });
    p.gap(16.0);
}

/// The head of the wide plan.
pub fn title(p: &mut Pen, v: &CouncilView) {
    if v.head.view == View::Plan && !v.rows.is_empty() {
        p.gap(14.0);
        p.within(20.0, 20.0, |p| p.strong("The plan", HEAD, Ink::Text));
    }
}
