//! The talk: turns with the threads of those who speak beside them.

use super::act::{CouncilAct, FieldId};
use super::cards::{dot, empty};
use super::colors::Ink;
use super::pen::{BODY, Pen, SMALL};
use super::view::{By, CouncilView, TurnView};
use super::wrap::Span;
use crate::scene::{Prim, Quad, Rect, Rgba};

/// Lines of a turn before it is folded.
const LINES: usize = 8;
/// Where the text begins, in points.
const TEXT: f32 = 44.0;

/// Where the thread of a lane runs, in points.
fn lane_x(v: &CouncilView, lane: usize) -> f32 {
    let n = v.lanes.len().max(2) as f32;
    12.0 + 12.0 * lane as f32 / (n - 1.0) * (n - 1.0).min(2.0)
}

pub fn draw(p: &mut Pen, v: &CouncilView) {
    let t = &v.talk;
    if t.turns.is_empty() && t.sealed.is_none() {
        empty(p, "Nobody has said anything yet.", "Write to both, or to one of them.");
    }
    p.gap(8.0);
    if t.older > 0 {
        older(p, t.older);
    }
    turns(p, v, &t.turns);
    if let Some(answers) = &t.sealed {
        sealed(p, v, answers);
    }
    for (lane, words) in &t.now {
        let (name, ink) = v.who(*lane);
        let (x, y) = (p.x + lane_x(v, *lane) * p.s(), p.y + 9.0 * p.s());
        dot(p, (x, y), 4.0, ink, true);
        p.within(TEXT, 16.0, |p| p.text(&[Span::new(name, ink).bold(), Span::new(format!(" {words}"), Ink::Dim)], 12.0, 2));
        p.gap(6.0);
    }
    if t.rests {
        p.gap(6.0);
        p.within(TEXT, 16.0, |p| {
            p.para("They have said what they had. Go on, or say something.", BODY, Ink::Dim);
            p.gap(6.0);
            p.buttons(&[super::view::Button::new("Go on", CouncilAct::GoOn)]);
        });
    }
    p.gap(12.0);
}

pub fn older(p: &mut Pen, n: usize) {
    p.within(TEXT, 16.0, |p| {
        let text = if n == 1 { "1 more turn before this".into() } else { format!("{n} more turns before this") };
        p.link(&text, CouncilAct::Older);
    });
}

/// Turns in their order, each with its dot on the thread of who spoke.
pub fn turns(p: &mut Pen, v: &CouncilView, turns: &[TurnView]) {
    let (s, at, top) = (p.s(), p.sheet.out.len(), p.y);
    for t in turns {
        turn(p, v, t);
    }
    // The threads run behind all of it, from the first to the last.
    let pal = p.sheet.pal;
    let mut lines = Vec::new();
    for lane in 0..v.lanes.len() {
        let color = pal.ink(v.who(lane).1);
        let dashed = v.head.paused || (v.head.blind && lane % 2 == 1);
        line(&mut lines, (p.x + lane_x(v, lane) * s, top, p.y), 1.7 * s, color, dashed.then_some(s));
    }
    p.sheet.out.splice(at..at, lines);
}

/// A line down, dashed with `dash` as the scale.
fn line(out: &mut Vec<Prim>, (x, top, end): (f32, f32, f32), w: f32, color: Rgba, dash: Option<f32>) {
    let (on, step) = dash.map_or((end - top, end - top), |s| (5.0 * s, 9.0 * s));
    let mut y = top;
    while y < end && step > 0.0 {
        out.push(Prim::Quad(Quad::fill(Rect::new(x - w / 2.0, y, w, on.min(end - y)), 0.0, color)));
        y += step;
    }
}

fn turn(p: &mut Pen, v: &CouncilView, t: &TurnView) {
    let (s, pal, top, at) = (p.s(), p.sheet.pal, p.y, p.sheet.out.len());
    p.gap(if t.same { 4.0 } else { 9.0 });
    let y = p.y + 9.0 * s;
    p.within(TEXT, 16.0, |p| {
        who(p, v, t);
        if let Some(quote) = &t.quote {
            p.barred(pal.line, false, |p| {
                p.text(&[Span::new(quote, Ink::Dim)], SMALL, 2);
            });
        }
        let most = if t.open { usize::MAX } else { LINES };
        let folded = p.text(&[Span::new(&t.text, if t.by == By::Nyx { Ink::Dim } else { Ink::Text })], BODY, most);
        if folded && !t.selected {
            p.link("Show all of it", CouncilAct::SelectTurn(t.id.clone()));
        } else if folded || (t.open && t.selected) {
            p.link(if folded { "Show all of it" } else { "Show less" }, CouncilAct::Fold);
        }
        for (text, act) in &t.links {
            p.link(text, act.clone());
        }
        if let Some((name, id)) = &t.branch {
            p.link(&format!("Branch {name} began here"), CouncilAct::Branch(id.clone()));
        }
        if !t.buttons.is_empty() {
            p.gap(6.0);
            p.buttons(&t.buttons);
        }
        if let Some(f) = &t.fork {
            p.gap(6.0);
            p.field(f);
        }
    });
    p.gap(4.0);
    let area = Rect::new(p.x, top, p.w, p.y - top);
    if t.selected {
        let under = Rect::new(area.x + 34.0 * s, area.y + 2.0 * s, area.w - 42.0 * s, area.h - 4.0 * s);
        p.sheet.out.insert(at, Prim::Quad(Quad::fill(under, 8.0 * s, pal.lift)));
    }
    if t.new {
        p.sheet.quad(Rect::new(p.x + p.w - 8.0 * s, y - 2.5 * s, 5.0 * s, 5.0 * s), 2.5 * s, pal.need);
    }
    mark(p, v, t, y);
    // Under what is in the turn, which was added before it.
    let act = CouncilAct::SelectTurn(t.id.clone());
    let n = p.sheet.hits.len();
    p.sheet.hit(area, act);
    let hit = p.sheet.hits.remove(n);
    let first = p.sheet.hits.iter().position(|(r, _)| r.y >= top && r.x >= area.x).unwrap_or(n);
    p.sheet.hits.insert(first, hit);
}

/// Who speaks to whom, left out where the one before is the same.
fn who(p: &mut Pen, v: &CouncilView, t: &TurnView) {
    let mut spans = Vec::new();
    let mut say = |text: String, ink: Ink, bold: bool| {
        let span = Span::new(text, ink);
        spans.push(if bold { span.bold() } else { span });
    };
    match t.by {
        By::Nyx => return,
        _ if t.same && !t.idea && !t.guided && !t.assigned => return,
        By::Lane(n) => say(v.who(n).0.to_owned(), v.who(n).1, true),
        By::You => say("You".into(), Ink::You, true),
        By::Whisper(n) => {
            say("You".into(), Ink::You, true);
            say(format!(" to {} only", v.who(n).0), v.who(n).1, false);
        }
        By::Asks(n) => {
            say(v.who(n).0.to_owned(), v.who(n).1, true);
            say(" to you only".into(), Ink::You, false);
        }
    }
    if !t.kind.is_empty() {
        say(format!(" {}", t.kind), Ink::Dim, false);
    }
    if t.idea {
        say("  an idea".into(), Ink::Branch, false);
    }
    if t.guided {
        say("  after private advice".into(), Ink::Dim, false);
    }
    if t.assigned {
        say("  plays the other side, not its own view".into(), Ink::Dim, false);
    }
    p.text(&spans, 12.0, 2);
}

/// The dot of a turn on its thread, and the line of the person across.
fn mark(p: &mut Pen, v: &CouncilView, t: &TurnView, y: f32) {
    let (s, pal, x) = (p.s(), p.sheet.pal, p.x);
    match t.by {
        By::Lane(n) => {
            dot(p, (x + lane_x(v, n) * s, y), if t.same { 2.5 } else { 4.0 }, v.who(n).1, false);
            if t.guided {
                p.sheet.quad(Rect::new(x + 2.0 * s, y - 0.7 * s, (lane_x(v, n) - 6.0) * s, 1.4 * s), 0.0, pal.you);
            }
        }
        By::You => p.sheet.quad(Rect::new(x + 2.0 * s, y - 1.2 * s, 28.0 * s, 2.4 * s), 0.0, pal.you),
        By::Whisper(n) | By::Asks(n) => {
            let end = x + lane_x(v, n) * s;
            let mut at = x + 2.0 * s;
            while at < end - 4.0 * s {
                p.sheet.quad(Rect::new(at, y - 0.9 * s, (3.0 * s).min(end - at), 1.8 * s), 0.0, pal.you);
                at += 5.0 * s;
            }
            dot(p, (end, y), 4.0, v.who(n).1, true);
        }
        By::Nyx => {}
    }
    if t.branch.is_some() {
        p.sheet.quad(Rect::new(x + lane_x(v, v.lanes.len().saturating_sub(1)) * s, y + 5.0 * s, 12.0 * s, 1.7 * s), 0.0, pal.branch);
    }
}

/// A question to all that nobody sees the answers of yet.
fn sealed(p: &mut Pen, v: &CouncilView, answers: &[(usize, bool)]) {
    let ground = p.sheet.pal.sealed;
    p.gap(8.0);
    p.within(TEXT, 16.0, |p| {
        p.card(ground, None, |p| {
            p.strong("Asked sealed. Neither sees the other's answer.", 12.5, Ink::Text);
            for (lane, done) in answers {
                let (name, ink) = v.who(*lane);
                p.text(&[Span::new(name, ink).bold(), Span::new(if *done { " is ready" } else { " writes" }, Ink::Dim)], 12.0, 1);
            }
        });
    });
}

/// The field at the foot of the surface.
pub fn foot(p: &mut Pen, v: &CouncilView) {
    let Some(f) = v.field.as_ref().filter(|f| f.id == FieldId::Say) else { return };
    p.rule();
    if v.talk.new > 0 && v.head.view == super::act::View::Talk {
        p.within(TEXT, 16.0, |p| {
            let n = v.talk.new;
            p.link(&format!("↓ {n} new"), CouncilAct::Show(super::act::View::Talk));
        });
    }
    p.gap(8.0);
    p.within(12.0, 12.0, |p| p.field(f));
    p.gap(10.0);
}
