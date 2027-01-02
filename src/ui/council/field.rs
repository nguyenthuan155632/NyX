//! The field: what the person writes, and who gets it. A whisper, a question
//! that is sealed and a word to all look different before anything is sent.

use unicode_segmentation::UnicodeSegmentation;

use super::act::{CouncilAct, To};
use super::colors::Ink;
use super::pen::{BODY, Pen, SMALL};
use super::view::FieldView;
use super::wrap::{cut, rows};
use crate::scene::{Font, Rect, Rgba};

/// Lines of a field that are shown at once.
const MOST: usize = 8;

pub fn draw(p: &mut Pen, f: &FieldView) {
    receivers(p, f);
    let (s, pal) = (p.s(), p.sheet.pal);
    let (px, lead) = (BODY * s, 20.0 * s);
    let send = if f.send.text.is_empty() { 0.0 } else { p.sheet.button_width(&f.send).min(p.w * 0.5) };
    let inner = (p.w - 24.0 * s - if send > 0.0 { send + 8.0 * s } else { 0.0 }).max(20.0 * s);
    let text = &f.edit.text;
    let lines = rows(p.sheet.m, text, Font::Ui, px, inner);
    let caret = f.edit.caret.min(text.len());
    let at = lines.iter().rposition(|r| r.start <= caret).unwrap_or(0);
    // The line with the caret is always in view.
    let first = (at + 1).saturating_sub(MOST);
    let shown = &lines[first..lines.len().min(first + MOST)];
    let h = (shown.len() as f32 * lead + 14.0 * s).max(34.0 * s);
    let area = Rect::new(p.x, p.y, p.w, h);
    let edge = match f.to {
        To::One(_) => pal.ink(f.receivers.iter().find(|r| r.2 == f.to).map_or(Ink::Dim, |r| r.1)),
        _ if f.keys => pal.you,
        _ => pal.line,
    };
    let fill = if f.to == To::Sealed { pal.sealed } else { pal.lift };
    if matches!(f.to, To::One(_)) {
        p.sheet.quad(area, 8.0 * s, fill);
        dashes(p, area, edge);
    } else {
        p.sheet.framed(area, 8.0 * s, fill, edge);
    }
    p.sheet.hit(area, CouncilAct::Write(f.id, None));
    let (x, top) = (p.x + 12.0 * s, p.y + 7.0 * s);
    if text.is_empty() {
        p.sheet.line((x + 3.0 * s, top + lead / 2.0), &f.hint, Font::Ui, BODY, Ink::Dim, inner);
    }
    for (n, row) in shown.iter().enumerate() {
        line(p, f, (x, top + lead * n as f32), lead, row);
    }
    if f.keys {
        let before = p.sheet.width(&text[lines[at].start..caret], Font::Ui, BODY).min(inner);
        let y = top + lead * (at - first) as f32;
        let bar = Rect::new(x + before, y + 2.5 * s, (1.5 * s).max(1.0), lead - 5.0 * s);
        p.sheet.quad(bar, 0.0, pal.you);
        p.sheet.caret = Some(bar);
    }
    if send > 0.0 {
        let b = Rect::new(p.x + p.w - send - 4.0 * s, p.y + h - 30.0 * s, send, 26.0 * s);
        p.sheet.button(b, &f.send);
    }
    p.y += h;
    if let Some((text, ink)) = &f.warns {
        p.gap(3.0);
        p.para(text, SMALL, *ink);
    }
}

/// One line of the text, with its words as places for the caret.
fn line(p: &mut Pen, f: &FieldView, (x, y): (f32, f32), lead: f32, row: &std::ops::Range<usize>) {
    let (s, pal, text) = (p.s(), p.sheet.pal, &f.edit.text);
    let words = &text[row.clone()];
    if words.is_empty() {
        return;
    }
    let w = p.sheet.width(words.trim_end(), Font::Ui, BODY);
    if f.edit.selected {
        let you = pal.you_fill;
        p.sheet.quad(Rect::new(x, y + s, w, lead - 2.0 * s), 3.0 * s, you);
    }
    p.sheet.line((x, y + lead / 2.0), words.trim_end(), Font::Ui, BODY, Ink::Text, f32::MAX);
    if let Some((from, to)) = f.edit.preedit {
        let (from, to) = (from.clamp(row.start, row.end), to.clamp(row.start, row.end));
        if from < to {
            let (a, b) = (p.sheet.width(&text[row.start..from], Font::Ui, BODY), p.sheet.width(&text[row.start..to], Font::Ui, BODY));
            p.sheet.quad(Rect::new(x + a, y + lead - 3.0 * s, b - a, s), 0.0, pal.text);
        }
    }
    let mut at = x;
    for (i, word) in words.split_word_bound_indices() {
        let w = p.sheet.width(word, Font::Ui, BODY);
        let (start, end) = (row.start + i, row.start + i + word.len());
        p.sheet.hit(Rect::new(at, y, w / 2.0, lead), CouncilAct::Write(f.id, Some(start)));
        p.sheet.hit(Rect::new(at + w / 2.0, y, w / 2.0, lead), CouncilAct::Write(f.id, Some(end)));
        at += w;
    }
}

/// Who can get it, as words beside each other.
fn receivers(p: &mut Pen, f: &FieldView) {
    if f.receivers.is_empty() {
        return;
    }
    let (s, pal) = (p.s(), p.sheet.pal);
    let (h, mut x) = (24.0 * s, p.x);
    for (name, ink, to) in &f.receivers {
        let name = cut(p.sheet.m, name, Font::UiMedium, 12.0 * s, p.w - 16.0 * s);
        let w = p.sheet.width(&name, Font::UiMedium, 12.0) + 16.0 * s;
        if x > p.x && x + w > p.x + p.w {
            x = p.x;
            p.y += h;
        }
        let r = Rect::new(x, p.y, w, h);
        if *to == f.to {
            p.sheet.quad(r, 6.0 * s, pal.on);
        }
        let ink = if *to == f.to { *ink } else { Ink::Dim };
        p.sheet.line((x + 8.0 * s, p.y + h / 2.0), &name, Font::UiMedium, 12.0, ink, w);
        p.sheet.hit(r, CouncilAct::Receiver(*to));
        x += w + 2.0 * s;
    }
    p.y += h;
    if let Some(on) = &f.on {
        p.para(on, SMALL, Ink::Dim);
    }
    p.gap(4.0);
}

/// A dashed edge around `r`.
fn dashes(p: &mut Pen, r: Rect, color: Rgba) {
    let s = p.s();
    let (on, step, w) = (6.0 * s, 10.0 * s, (1.5 * s).max(1.0));
    let mut x = r.x + 4.0 * s;
    while x < r.x + r.w - 4.0 * s {
        let len = on.min(r.x + r.w - 4.0 * s - x);
        p.sheet.quad(Rect::new(x, r.y, len, w), 0.0, color);
        p.sheet.quad(Rect::new(x, r.y + r.h - w, len, w), 0.0, color);
        x += step;
    }
    let mut y = r.y + 4.0 * s;
    while y < r.y + r.h - 4.0 * s {
        let len = on.min(r.y + r.h - 4.0 * s - y);
        p.sheet.quad(Rect::new(r.x, y, w, len), 0.0, color);
        p.sheet.quad(Rect::new(r.x + r.w - w, y, w, len), 0.0, color);
        y += step;
    }
}
