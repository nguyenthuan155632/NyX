//! The approval: what is agreed and what is not, what changed since the last
//! one, and the one button that approves this revision and no other.

use super::colors::Ink;
use super::pen::{BODY, HEAD, Pen, SMALL};
use super::view::{ApproveState, ApproveView, CompareView, CouncilView, DifferView};
use super::wrap::Span;
use crate::scene::{Font, Prim, Quad, Rect};

pub fn draw(p: &mut Pen, v: &CouncilView, a: &ApproveView) {
    let (title, ink) = match a.state {
        ApproveState::NotReady => ("The plan is not ready", Ink::Text),
        ApproveState::Ready => ("Approve the plan", Ink::Text),
        ApproveState::Approved => ("The plan is approved", Ink::You),
        ApproveState::Changed => ("The plan changed after your approval", Ink::Need),
    };
    p.strong(title, HEAD, ink);
    p.text(&[Span::new(&a.name, Ink::Dim).mono()], 12.0, 2);
    p.gap(10.0);
    for (n, what, warn) in &a.counts {
        let (s, y) = (p.s(), p.y + 11.0 * p.s());
        let ink = if *warn { Ink::Need } else { Ink::Text };
        p.sheet.line((p.x, y), &n.to_string(), Font::MonoBold, BODY, ink, 34.0 * s);
        p.within(36.0, 0.0, |p| {
            p.gap(1.5);
            p.para(what, BODY, ink);
        });
        p.gap(3.0);
    }
    if !a.keeps.is_empty() {
        p.part("What stays said against it");
        for (lane, text, then, objection) in &a.keeps {
            let (name, ink) = v.who(*lane);
            let color = p.sheet.pal.ink(ink);
            p.barred(color, false, |p| {
                let kind = if *objection { " objects: " } else { " has a concern: " };
                p.text(&[Span::new(name, ink).bold(), Span::new(kind, Ink::Dim), Span::new(text, Ink::Text)], 12.5, 8);
                if !then.is_empty() {
                    p.para(then, SMALL, Ink::Dim);
                }
            });
            p.gap(7.0);
        }
    }
    if let Some(before) = &a.before {
        changed(p, a, before);
    }
    if !a.tasks.is_empty() {
        p.part("Who does what");
        for (lane, title, files) in &a.tasks {
            let (name, ink) = lane.map_or(("Nobody yet", Ink::Dim), |n| v.who(n));
            p.text(&[Span::new(name, ink).bold(), Span::new(format!("  {title}"), Ink::Text)], 12.5, 4);
            if !files.is_empty() {
                p.text(&[Span::new(files, Ink::Dim).mono()], SMALL, 4);
            }
            p.gap(5.0);
        }
    }
    if !a.checks.is_empty() {
        p.part("Commands NyX runs to check it");
        for (command, new) in &a.checks {
            let mut spans = vec![Span::new(command, Ink::Text).mono()];
            if *new {
                spans.push(Span::new("  new", Ink::Need).bold());
            }
            p.text(&spans, 12.0, 4);
            p.gap(3.0);
        }
    }
    if let Some(text) = &a.challenge {
        p.gap(12.0);
        p.para(text, BODY, Ink::Need);
    }
    p.gap(14.0);
    p.text(
        &[Span::new("It approves exactly this revision. Nothing reaches your branch before you land it. To land on ", Ink::Dim), Span::new(&a.target, Ink::Text).bold(), Span::new(".", Ink::Dim)],
        12.5,
        6,
    );
    p.gap(10.0);
    if let Some(f) = &a.why {
        p.field(f);
        p.gap(8.0);
    }
    p.buttons(&a.buttons);
}

fn changed(p: &mut Pen, a: &ApproveView, before: &str) {
    let pal = p.sheet.pal;
    if !a.changed.is_empty() {
        p.part(&format!("Changed since {before}"));
    }
    for (name, old, new) in &a.changed {
        p.strong(name, 12.5, Ink::Text);
        p.gap(2.0);
        for (text, fill, sign) in [(old, pal.del, "−"), (new, pal.add, "+")] {
            let Some(text) = text else { continue };
            let (at, top, s) = (p.sheet.out.len(), p.y, p.s());
            p.gap(3.0);
            p.within(8.0, 8.0, |p| p.text(&[Span::new(format!("{sign} "), Ink::Dim).mono(), Span::new(text, Ink::Text)], 12.5, 12));
            p.gap(3.0);
            let r = Rect::new(p.x, top, p.w, p.y - top);
            p.sheet.out.insert(at, Prim::Quad(Quad::fill(r, 4.0 * s, fill)));
            p.gap(2.0);
        }
        p.gap(6.0);
    }
    if !a.waits.is_empty() {
        p.part("Waits for your approval of that");
        for w in &a.waits {
            p.para(w, 12.5, Ink::Text);
            p.gap(2.0);
        }
    }
    if a.nothing_holds {
        p.gap(6.0);
        p.para("Nothing of the approval before holds.", 12.5, Ink::Need);
    } else if !a.changed.is_empty() {
        p.gap(6.0);
        p.para("The rest stays approved and goes on.", 12.5, Ink::Dim);
    }
}

pub fn compare(p: &mut Pen, c: &CompareView) {
    p.strong(if c.moments { "Two moments" } else { "Two branches" }, HEAD, Ink::Text);
    p.gap(4.0);
    let same = match c.same {
        0 => "No point is the same in both.".into(),
        1 => "1 point is the same in both.".into(),
        n => format!("{n} points are the same in both."),
    };
    p.para(&same, BODY, Ink::Dim);
    if c.sides.iter().all(|(_, d)| d.is_empty()) {
        p.gap(8.0);
        p.para("They do not differ.", BODY, Ink::Text);
    } else if p.w > 440.0 * p.s() {
        p.gap(14.0);
        p.columns(&[1.0, 1.0], |n, p| side(p, &c.sides[n]));
    } else {
        for s in &c.sides {
            p.gap(14.0);
            side(p, s);
        }
    }
    p.gap(14.0);
    p.buttons(&c.buttons);
}

fn side(p: &mut Pen, (name, differs): &(String, Vec<DifferView>)) {
    p.strong(name, BODY, Ink::Branch);
    if differs.is_empty() {
        p.para("has nothing that the other has not", 12.5, Ink::Dim);
    }
    for d in differs {
        p.gap(8.0);
        p.strong(&d.title, 12.5, Ink::Text);
        p.para(&d.words, SMALL, Ink::Dim);
        p.text(&[Span::new(&d.text, Ink::Text)], 12.5, 8);
        if let Some(take) = &d.take {
            p.gap(5.0);
            p.buttons(std::slice::from_ref(take));
        }
    }
}
