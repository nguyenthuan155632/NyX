//! One point: how it stands, what each says, how it came to that, and the ways
//! on.

use super::act::CouncilAct;
use super::cards::{experiment, pair};
use super::colors::Ink;
use super::pen::{BODY, Pen, SMALL, TITLE};
use super::talk;
use super::view::{CouncilView, DeadlockView, StanceView, Step, TopicView};
use super::wrap::Span;

pub fn draw(p: &mut Pen, v: &CouncilView, t: &TopicView, back: bool) {
    let pal = p.sheet.pal;
    p.gap(10.0);
    p.within(16.0, 16.0, |p| {
        if back {
            p.link("‹ The plan", CouncilAct::Back);
        }
        p.text(&[Span::new(&t.title, Ink::Text).bold()], TITLE, 4);
        p.para(&t.words, 12.0, Ink::Dim);
        for warn in &t.warns {
            p.gap(3.0);
            p.para(warn, 12.5, Ink::Need);
        }
        if let Some(text) = &t.wording {
            p.gap(8.0);
            p.para(text, BODY, Ink::Text);
        }
        if let Some(d) = &t.deadlock {
            p.gap(10.0);
            deadlock(p, v, d);
        }
        p.gap(6.0);
        for s in &t.stances {
            stance(p, v, s);
        }
        if let Some(e) = &t.experiment {
            p.gap(8.0);
            experiment(p, e);
        }
        if let Some(f) = &t.own {
            p.gap(10.0);
            p.field(f);
        }
        if !t.buttons.is_empty() {
            p.gap(12.0);
            p.buttons(&t.buttons);
        }
        if t.history.len() > 1 {
            p.part("How it came to that");
            for step in &t.history {
                history(p, v, step);
            }
        }
        for below in &t.below {
            p.gap(6.0);
            p.para(below, 12.5, Ink::Dim);
        }
        if !t.links.is_empty() {
            p.gap(8.0);
            for (text, act) in &t.links {
                p.link(text, act.clone());
            }
        }
    });
    if !t.turns.is_empty() {
        p.gap(10.0);
        p.within(16.0, 16.0, |p| {
            p.sheet.quad(crate::scene::Rect::new(p.x, p.y, p.w, p.sheet.hair), 0.0, pal.hair);
            p.part("What was said on it");
        });
        if t.older > 0 {
            talk::older(p, t.older);
        }
        talk::turns(p, v, &t.turns);
    }
    p.gap(14.0);
}

fn stance(p: &mut Pen, v: &CouncilView, s: &StanceView) {
    let (name, ink) = v.who(s.lane);
    let color = p.sheet.pal.ink(ink);
    p.gap(7.0);
    p.barred(color, v.head.blind && s.lane % 2 == 1, |p| {
        let words = Span::new(format!(" {}", s.words), if s.quiet { Ink::Dim } else { Ink::Text });
        p.text(&[Span::new(name, ink).bold(), words], BODY, 12);
        if let Some(why) = &s.why {
            p.para(why, 12.5, Ink::Text);
        }
        let about: Vec<&str> = [s.confidence.as_str(), s.backed].into_iter().filter(|t| !t.is_empty()).collect();
        if !about.is_empty() {
            p.para(&about.join(" · "), SMALL, Ink::Dim);
        }
    });
}

fn history(p: &mut Pen, v: &CouncilView, step: &Step) {
    let (name, ink) = step.lane.map_or(("The point", Ink::Text), |n| v.who(n));
    pair(p, (name, ink), &step.words, Ink::Text);
    if let Some((why, reasoned)) = &step.why {
        p.y -= 4.0 * p.s();
        p.para(why, SMALL, if *reasoned { Ink::Dim } else { Ink::Need });
        p.gap(6.0);
    }
}

/// The card of a point that talk does not settle.
fn deadlock(p: &mut Pen, v: &CouncilView, d: &DeadlockView) {
    let fill = p.sheet.pal.need_fill;
    p.card(fill, None, |p| {
        p.strong("Talk does not settle this. You decide.", BODY, Ink::Need);
        if !d.agreed.is_empty() {
            p.gap(6.0);
            p.text(&[Span::new("They agree on: ", Ink::Dim), Span::new(d.agreed.join("; "), Ink::Text)], 12.5, 8);
        }
        for (lane, text, change) in &d.positions {
            let (name, ink) = v.who(*lane);
            p.gap(8.0);
            let color = p.sheet.pal.ink(ink);
            p.barred(color, false, |p| {
                p.strong(name, 12.5, ink);
                p.para(text, BODY, Ink::Text);
                if !change.is_empty() {
                    p.text(&[Span::new("Would change its mind by: ", Ink::Dim), Span::new(change, Ink::Text)], 12.0, 6);
                }
            });
        }
        p.gap(10.0);
        p.buttons(&d.ways);
        if !d.waits.is_empty() {
            p.gap(6.0);
            p.para(&d.waits, SMALL, Ink::Dim);
        }
    });
}
