//! What is said under the head: how it is shared, what went wrong, who has
//! news, and the one thing that only the person can do.

use super::colors::Ink;
use super::pen::{BODY, Pen, SMALL};
use super::view::{CouncilView, ExperimentView, NeedCard, NoticeView};
use super::wrap::Span;
use crate::scene::Rect;

/// A participant: its name, how it is, and what it does.
pub fn lane(p: &mut Pen, v: &CouncilView, n: usize) {
    let Some(l) = v.lanes.get(n) else { return };
    let (name, ink) = v.who(n);
    p.strong(name, BODY, ink);
    p.para(&l.state, SMALL, Ink::Dim);
    if let Some(now) = &l.now {
        p.text(&[Span::new(now, Ink::Dim)], SMALL, 2);
    }
    if l.guided {
        p.para("after private advice", SMALL, ink);
    }
    if l.unsure {
        p.para("known by its own word only", SMALL, Ink::Need);
    }
}

/// How it is shared, as a sentence, in every open form.
pub fn boundary(p: &mut Pen, v: &CouncilView) {
    if v.head.line.is_empty() {
        return;
    }
    p.gap(8.0);
    p.within(16.0, 14.0, |p| p.para(&v.head.line, 12.0, Ink::Dim));
    p.gap(8.0);
    p.rule();
}

pub fn notice(p: &mut Pen, n: &NoticeView) {
    let pal = p.sheet.pal;
    let fill = match n.ink {
        Ink::Bad => pal.del,
        Ink::Need => pal.need_fill,
        _ => pal.lift,
    };
    p.gap(8.0);
    p.within(12.0, 12.0, |p| {
        p.card(fill, None, |p| {
            p.para(&n.text, BODY, n.ink);
            if let Some(sentence) = &n.sentence {
                p.gap(5.0);
                p.text(&[Span::new(sentence, Ink::Text).mono()], 12.0, 4);
            }
            if !n.buttons.is_empty() {
                p.gap(9.0);
                p.buttons(&n.buttons);
            }
        });
    });
}

/// One at a time, with at most two buttons.
pub fn need(p: &mut Pen, n: &NeedCard, more: usize) {
    let pal = p.sheet.pal;
    let (fill, ink) = if n.urgent { (pal.need_fill, Ink::Need) } else { (pal.lift, Ink::Text) };
    p.gap(8.0);
    p.within(12.0, 12.0, |p| {
        p.card(fill, None, |p| {
            let mut spans = vec![Span::new(&n.text, ink).bold()];
            if more > 0 {
                spans.push(Span::new(format!("  and {more} more"), Ink::Dim));
            }
            p.text(&spans, BODY, 6);
            if !n.buttons.is_empty() {
                p.gap(9.0);
                p.buttons(&n.buttons);
            }
        });
    });
}

pub fn experiment(p: &mut Pen, e: &ExperimentView) {
    let pal = p.sheet.pal;
    p.card(pal.lift, Some(pal.line), |p| {
        p.strong(&e.state, SMALL, Ink::Dim);
        p.para(&e.claim, BODY, Ink::Text);
        p.gap(4.0);
        for (name, text) in [("It holds if", &e.holds_if), ("It fails if", &e.fails_if), ("It runs", &e.where_)] {
            if !text.is_empty() {
                p.text(&[Span::new(format!("{name} "), Ink::Dim), Span::new(text, Ink::Text)], 12.0, 6);
            }
        }
    });
}

/// A name and what belongs to it, in two columns where there is room.
pub fn pair(p: &mut Pen, name: (&str, Ink), text: &str, ink: Ink) {
    if p.w > 380.0 * p.s() {
        p.columns(&[1.0, 2.6], |n, p| match n {
            0 => p.strong(name.0, 12.5, name.1),
            _ => p.para(text, 12.5, ink),
        });
    } else {
        p.strong(name.0, 12.5, name.1);
        p.para(text, 12.5, ink);
    }
    p.gap(5.0);
}

/// An empty part says what will be there.
pub fn empty(p: &mut Pen, title: &str, about: &str) {
    p.gap(28.0);
    p.within(20.0, 20.0, |p| {
        p.strong(title, BODY, Ink::Text);
        p.gap(4.0);
        p.para(about, BODY, Ink::Dim);
    });
}

/// A dot, as of a turn: filled, or only its edge.
pub fn dot(p: &mut Pen, (x, y): (f32, f32), r: f32, ink: Ink, open: bool) {
    let (s, pal) = (p.s(), p.sheet.pal);
    let (r, color) = (r * s, pal.ink(ink));
    let rect = Rect::new(x - r, y - r, 2.0 * r, 2.0 * r);
    let quad = crate::scene::Quad { rect, radius: r, fill: if open { pal.surface } else { color }, border: color, border_width: 1.5 * s };
    p.sheet.out.push(crate::scene::Prim::Quad(quad));
}
