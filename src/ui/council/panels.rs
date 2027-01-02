//! What lies in the place of the three views: the start, the objective, the
//! memory of the project, the card after a stop, and the keys.

use nyx_council::Mode;

use super::act::CouncilAct;
use super::approve;
use super::colors::Ink;
use super::keys::KEYS;
use super::pen::{BODY, HEAD, Pen, SMALL, TARGET};
use super::view::{Button, CouncilView, FieldView, MemoryItem, MemoryView, PanelView, RecoveredView, StartSeat, StartView};
use super::wrap::Span;
use crate::scene::{Font, Rect};

pub fn draw(p: &mut Pen, v: &CouncilView, panel: &PanelView) {
    p.gap(16.0);
    // Lines longer than this are hard to read.
    let side = ((p.w / p.s() - 680.0) / 2.0).max(20.0);
    p.within(side, side, |p| match panel {
        PanelView::Start(s) => start(p, s),
        PanelView::Objective { field, approved } => objective(p, field, *approved),
        PanelView::Approve(a) => approve::draw(p, v, a),
        PanelView::Compare(c) => approve::compare(p, c),
        PanelView::Memory(m) => memory(p, m),
        PanelView::Recovered(r) => recovered(p, v, r),
        PanelView::Keys => keys(p),
    });
    p.gap(20.0);
}

fn start(p: &mut Pen, v: &StartView) {
    p.strong("A Council", HEAD, Ink::Text);
    p.para("Two agents think alone, then compare. You decide.", BODY, Ink::Dim);
    if v.starting {
        p.gap(12.0);
        v.seats.iter().filter(|s| s.chosen).for_each(|s| {
            p.text(&[Span::new(&s.name, s.ink).bold(), Span::new(format!("  {}", s.about), Ink::Dim)], BODY, 3);
            p.gap(4.0);
        });
        wrong(p, v);
        return;
    }
    p.part("What is it about?");
    p.field(&v.objective);
    p.part("How do they work?");
    modes(p, v.mode);
    p.part("Who takes part?");
    for (n, seat) in v.seats.iter().enumerate() {
        start_seat(p, n, seat);
        p.gap(4.0);
    }
    if !v.folder.is_empty() {
        p.gap(2.0);
        p.para(&v.folder, SMALL, Ink::Dim);
    }
    p.part("What may happen?");
    p.tick("Each company may read what the other's agent publishes", Some("What Claude Code writes here goes to OpenAI, and what Codex writes goes to Anthropic."), v.shared, Some(CouncilAct::Shared));
    p.gap(4.0);
    p.tick("NyX may wake them when something waits for them", Some("It writes one line into their terminal, and only while they rest. Each wake-up costs tokens."), v.wake, Some(CouncilAct::Wake));
    if v.wake {
        p.within(26.0, 0.0, |p| {
            p.para("At most this often", SMALL, Ink::Dim);
            p.gap(2.0);
            let w = p.w;
            p.w = w.min(150.0 * p.s());
            p.field(&v.limit);
            p.w = w;
        });
    }
    p.gap(4.0);
    p.tick("NyX may commit for an agent that cannot", Some("Only what you approved, on the branch of its own folder."), v.commits, Some(CouncilAct::Commits));
    wrong(p, v);
    p.gap(14.0);
    let go = Button::new("Start", CouncilAct::Start).keys("⌘↩").go().off(!v.ready);
    p.buttons(&[go, Button::new("Cancel", CouncilAct::ClosePanel).keys("Esc")]);
}

fn wrong(p: &mut Pen, v: &StartView) {
    if let Some(text) = &v.wrong {
        p.gap(12.0);
        p.para(text, BODY, Ink::Need);
    }
}

fn modes(p: &mut Pen, mode: Mode) {
    let all = [
        (Mode::Debate, "Debate", "They think alone, compare, and settle what is open."),
        (Mode::Build, "Build", "The same, and then they build what you approve."),
        (Mode::Explore, "Explore", "They talk from the start and look for ideas."),
        (Mode::Blind, "Blind comparison", "Each builds it alone. You judge without the names."),
    ];
    let s = p.s();
    let (mut x, h) = (p.x, 28.0 * s);
    for (m, name, _) in all {
        let w = p.sheet.width(name, Font::UiMedium, 12.5) + 20.0 * s;
        if x > p.x && x + w > p.x + p.w {
            x = p.x;
            p.y += h;
        }
        let r = Rect::new(x, p.y, w, h);
        if m == mode {
            let on = p.sheet.pal.on;
            p.sheet.quad(r, 7.0 * s, on);
        }
        p.sheet.line((x + 10.0 * s, p.y + h / 2.0), name, Font::UiMedium, 12.5, if m == mode { Ink::Text } else { Ink::Dim }, w);
        p.sheet.hit(r, CouncilAct::Mode(m));
        x += w + 3.0 * s;
    }
    p.y += h;
    p.gap(3.0);
    if let Some((_, _, about)) = all.iter().find(|(m, ..)| *m == mode) {
        p.para(about, SMALL, Ink::Dim);
    }
}

fn start_seat(p: &mut Pen, n: usize, seat: &StartSeat) {
    let about = if seat.taken { "is in another Council".to_owned() } else { seat.about.clone() };
    p.tick(&seat.name, Some(&about).filter(|a| !a.is_empty()).map(String::as_str), seat.chosen && !seat.taken, (!seat.taken).then_some(CouncilAct::Seat(n)));
    if seat.accepts_all {
        p.within(26.0, 0.0, |p| p.para("It makes changes without asking you. In a Council what another agent writes can lead to such a change.", SMALL, Ink::Need));
    }
}

fn objective(p: &mut Pen, field: &FieldView, approved: bool) {
    p.strong("What is it about?", HEAD, Ink::Text);
    p.gap(8.0);
    p.field(field);
    p.gap(8.0);
    if approved {
        p.para("The plan was approved for the old one. After this nothing of that approval holds.", BODY, Ink::Need);
    } else {
        p.para("Both are told at once.", BODY, Ink::Dim);
    }
    p.gap(12.0);
    p.buttons(&[Button::new("Change it", CouncilAct::SetObjective).keys("⌘↩").go(), Button::new("Leave it", CouncilAct::ClosePanel).keys("Esc")]);
}

fn memory(p: &mut Pen, m: &MemoryView) {
    p.strong("What was decided here", HEAD, Ink::Text);
    p.gap(8.0);
    p.field(&m.find);
    if let Some(text) = &m.damaged {
        p.gap(8.0);
        p.para(text, BODY, Ink::Need);
    }
    p.part("Who may read it");
    for (text, on, grant) in &m.grants {
        p.tick(text, None, *on, Some(CouncilAct::Grant(*grant)));
    }
    p.para(&m.may, SMALL, Ink::Dim);
    if m.alone {
        p.para("They think alone now, and do not see it until all are ready.", SMALL, Ink::Dim);
    }
    p.gap(12.0);
    if m.found.is_empty() {
        let (title, about) = match m.find.edit.text.trim().is_empty() {
            true => ("Nothing was decided here yet.", "What you approve with a plan is kept for this project."),
            false => ("Nothing like that was decided here.", "Try another word for it."),
        };
        p.strong(title, BODY, Ink::Text);
        p.para(about, BODY, Ink::Dim);
    }
    for item in &m.found {
        memory_item(p, item);
    }
}

fn memory_item(p: &mut Pen, i: &MemoryItem) {
    let top = p.y;
    p.rule();
    p.gap(9.0);
    p.strong(&i.title, BODY, Ink::Text);
    p.para(&i.about, SMALL, Ink::Dim);
    let head = Rect::new(p.x, top, p.w, (p.y - top).max(TARGET * p.s()));
    p.sheet.hit(head, CouncilAct::Memory(i.id.clone()));
    if i.open {
        p.gap(4.0);
        p.para(&i.wording, BODY, Ink::Text);
        if !i.why.is_empty() {
            p.gap(3.0);
            p.para(&i.why, 12.5, Ink::Dim);
        }
        for (title, all) in [("What else was thought of", &i.also), ("What was said against it", &i.objections)] {
            if !all.is_empty() {
                p.part(title);
                for text in all {
                    p.para(text, 12.5, Ink::Text);
                    p.gap(3.0);
                }
            }
        }
        if !i.evidence.is_empty() {
            p.gap(5.0);
            p.para(&i.evidence, 12.5, Ink::Dim);
        }
        if !i.buttons.is_empty() {
            p.gap(9.0);
            p.buttons(&i.buttons);
        }
    } else if !i.why.is_empty() {
        p.text(&[Span::new(&i.why, Ink::Dim)], 12.5, 2);
    }
    p.gap(10.0);
}

fn recovered(p: &mut Pen, v: &CouncilView, r: &RecoveredView) {
    p.strong("NyX was ended in the middle of it", HEAD, Ink::Text);
    p.gap(4.0);
    p.para(&format!("Kept: {}. Nothing goes on by itself.", r.kept), BODY, Ink::Text);
    if let Some(text) = &r.warns {
        p.gap(6.0);
        p.para(text, BODY, Ink::Need);
    }
    for (lane, state, buttons) in &r.seats {
        let (name, ink) = v.who(*lane);
        p.gap(12.0);
        p.text(&[Span::new(name, ink).bold(), Span::new(format!("  {state}"), Ink::Dim)], BODY, 3);
        if !buttons.is_empty() {
            p.gap(6.0);
            p.buttons(buttons);
        }
    }
    p.gap(16.0);
    p.buttons(&r.buttons);
}

fn keys(p: &mut Pen) {
    p.strong("Keys", HEAD, Ink::Text);
    for (title, keys) in KEYS {
        p.part(title);
        for (key, what) in *keys {
            let (s, y) = (p.s(), p.y + 11.0 * p.s());
            p.sheet.line((p.x, y), key, Font::Mono, 12.0, Ink::Dim, 84.0 * s);
            p.within(92.0, 0.0, |p| {
                p.gap(1.5);
                p.para(what, BODY, Ink::Text);
            });
            p.gap(2.0);
        }
    }
    p.gap(14.0);
    p.buttons(&[Button::new("Close", CouncilAct::ClosePanel).keys("Esc")]);
}
