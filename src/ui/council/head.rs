//! The head of the open forms: one line with how it is shared, the three
//! views, the branch, the past and the memory.

use nyx_council::Seq;

use super::act::{CouncilAct, PanelId, View};
use super::colors::Ink;
use super::pen::{Pen, SMALL, Sheet, TARGET};
use super::view::{BranchBar, CouncilView, Form, ReplayView};
use super::wrap::{Span, cut};
use crate::scene::{Font, Rect};

/// In points.
pub const HEIGHT: f32 = 40.0;
/// The room for "Compare" beside a branch.
const COMPARE: f32 = 70.0;

/// Something in the head that can be clicked.
struct Item {
    text: String,
    ink: Ink,
    on: bool,
    act: CouncilAct,
    w: f32,
}

pub fn draw(sheet: &mut Sheet, v: &CouncilView, w: f32) {
    let (s, pal) = (sheet.s, sheet.pal);
    let y = HEIGHT * s / 2.0;
    let item = |sheet: &mut Sheet, text: String, ink: Ink, on: bool, act: CouncilAct| {
        let text = cut(sheet.m, &text, Font::UiMedium, 12.5 * s, 130.0 * s);
        let w = (sheet.width(&text, Font::UiMedium, 12.5) + 18.0 * s).max(TARGET * s);
        Item { text, ink, on, act, w }
    };
    let shown = |view: View| v.head.view == view && v.panel.is_none();
    let evidence = if v.head.evidence > 0 { format!("Evidence {}", v.head.evidence) } else { "Evidence".into() };
    let views = [(View::Talk, "Talk".to_owned()), (View::Plan, "Plan".into()), (View::Evidence, evidence)]
        .map(|(view, text)| item(sheet, text, if shown(view) { Ink::Text } else { Ink::Dim }, shown(view), CouncilAct::Show(view)));
    // Before there is a Council there is nothing to go to.
    let none = v.head.word.is_empty();
    let views = if none { &[][..] } else { &views[..] };
    // From the right; those that come last go first when there is no room.
    let mut right = vec![item(sheet, "✕".into(), Ink::Dim, false, CouncilAct::Close)];
    right.push(item(sheet, if v.form == Form::Focused { "Smaller" } else { "Larger" }.into(), Ink::Dim, false, CouncilAct::Bigger));
    if let Some(b) = &v.head.branch {
        right.push(item(sheet, format!("{} ▾", b.name), if b.main { Ink::Text } else { Ink::Branch }, b.open, CouncilAct::Branches));
    }
    if !none {
        let past = v.replay.is_some();
        right.push(item(sheet, "Past".into(), if past { Ink::Text } else { Ink::Dim }, past, if past { CouncilAct::Now } else { CouncilAct::Past }));
    }
    let memory = v.panel.as_ref().is_some_and(|p| p.id() == PanelId::Memory);
    right.push(item(sheet, "Memory".into(), if memory { Ink::Text } else { Ink::Dim }, memory, CouncilAct::Panel(PanelId::Memory)));

    let put = |sheet: &mut Sheet, x: f32, i: &Item| {
        let r = Rect::new(x, y - 13.0 * s, i.w, 26.0 * s);
        if i.on {
            sheet.quad(r, 6.0 * s, pal.on);
        }
        sheet.line((x + 9.0 * s, y), &i.text, Font::UiMedium, 12.5, i.ink, i.w);
        sheet.hit(r, i.act.clone());
    };
    let edge = w - 6.0 * s;
    let middle: f32 = views.iter().map(|i| i.w + 2.0 * s).sum();
    // The word gives way to the views, and has its sentence in the next line.
    let word = sheet.width(&v.head.word, Font::UiMedium, 12.5) + 14.0 * s;
    let all = |right: &[Item]| right.iter().map(|i| i.w).sum::<f32>();
    while right.len() > 1 && 16.0 * s + word + middle + all(&right) > edge {
        right.pop();
    }
    let worded = 16.0 * s + word + middle + all(&right) <= edge;
    let mut x = 8.0 * s;
    if worded {
        x += 8.0 * s;
        sheet.line((x, y), &v.head.word, Font::UiMedium, 12.5, v.head.ink, word);
        x += word;
    }
    for i in views {
        if x + i.w > edge - all(&right) {
            break;
        }
        put(sheet, x, i);
        x += i.w + 2.0 * s;
    }
    let mut x = edge;
    for i in &right {
        x -= i.w;
        put(sheet, x, i);
    }
    let (hair, color) = (sheet.hair, pal.hair);
    sheet.quad(Rect::new(0.0, HEIGHT * s - hair, w, hair), 0.0, color);
}

/// The branches, while the list is open.
pub fn branches(p: &mut Pen, b: &BranchBar) {
    let (s, pal) = (p.s(), p.sheet.pal);
    p.gap(6.0);
    p.within(8.0, 8.0, |p| {
        for row in &b.all {
            let (top, at) = (p.y, p.sheet.out.len());
            p.gap(6.0);
            // Beside a name is what compares it with the one in view.
            p.within(10.0, if row.here { 10.0 } else { COMPARE + 10.0 }, |p| {
                p.text(&[Span::new(&row.name, if row.here { Ink::Branch } else { Ink::Text }).bold(), Span::new(format!("   {}", row.from), Ink::Dim)], 12.5, 2)
            });
            p.gap(6.0);
            let r = Rect::new(p.x, top, p.w, (p.y - top).max(TARGET * s));
            p.y = top + r.h;
            if row.here {
                p.sheet.out.insert(at, crate::scene::Prim::Quad(crate::scene::Quad::fill(r, 6.0 * s, pal.on)));
            }
            p.sheet.hit(r, CouncilAct::Branch(row.id.clone()));
            if !row.here {
                let c = Rect::new(r.x + r.w - COMPARE * s, r.y, COMPARE * s, r.h);
                p.sheet.line((c.x + 8.0 * s, c.y + c.h / 2.0), "Compare", Font::Ui, 12.0, Ink::Link, c.w - 8.0 * s);
                p.sheet.hit(c, CouncilAct::CompareWith(row.id.clone()));
            }
        }
    });
    p.gap(6.0);
    p.rule();
}

/// The line of the past: where it stands, and the moments that mattered.
pub fn replay(p: &mut Pen, v: &CouncilView, r: &ReplayView) {
    let (s, pal) = (p.s(), p.sheet.pal);
    p.rule();
    p.gap(9.0);
    p.within(16.0, 16.0, |p| {
        p.strong(&r.words, 12.5, Ink::Text);
        p.para("Only looking: nothing runs, nobody is told. Sealed things are shown as they were then.", SMALL, Ink::Dim);
        p.gap(4.0);
        let (h, line) = (TARGET * s, 2.0 * s);
        let y = p.y + h / 2.0;
        let at = |seq: Seq| p.x + p.w * (seq.saturating_sub(1)) as f32 / (r.last.max(2) - 1) as f32;
        let (here, end) = (at(r.at.min(r.last)), r.damaged.map_or(p.x + p.w, at));
        let (from, marks): (f32, Vec<(f32, Option<usize>, Seq)>) = (p.x, r.marks.iter().map(|(seq, lane)| (at(*seq), *lane, *seq)).collect());
        let whole = p.w;
        p.sheet.quad(Rect::new(from, y - line / 2.0, whole, line), 0.0, pal.line);
        p.sheet.quad(Rect::new(from, y - line / 2.0, here.min(end) - from, line), 0.0, pal.dim);
        for (n, (x, lane, seq)) in marks.iter().enumerate() {
            let ink = match lane {
                _ if *x > end => Ink::Line,
                Some(lane) => v.who(*lane).1,
                None => Ink::Text,
            };
            let color = pal.ink(ink);
            p.sheet.quad(Rect::new((x - s).clamp(from, from + whole - 2.0 * s), y - 6.0 * s, 2.0 * s, 12.0 * s), s, color);
            // Each takes the half way to its neighbours.
            let left = if n == 0 { from } else { (marks[n - 1].0 + x) / 2.0 };
            let right = marks.get(n + 1).map_or(from + whole, |next| (next.0 + x) / 2.0);
            if right > left && *x <= end {
                p.sheet.hit(Rect::new(left, y - h / 2.0, right - left, h), CouncilAct::Moment(*seq));
            }
        }
        let knob = 5.0 * s;
        p.sheet.quad(Rect::new((here - knob).clamp(from, from + whole - 2.0 * knob), y - knob, 2.0 * knob, 2.0 * knob), knob, pal.link);
        p.y += h;
        if r.damaged.is_some() {
            p.para("The record cannot be read after this point. What is before it is whole.", SMALL, Ink::Need);
        }
        if r.new > 0 {
            p.para(&format!("{} new since you look back", r.new), SMALL, Ink::Need);
        }
        p.gap(6.0);
        p.buttons(&r.buttons);
    });
    p.gap(10.0);
}
