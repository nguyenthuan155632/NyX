//! Lays out the parts of the surface: a pen goes down a column and leaves
//! text, buttons and boxes. There is no clipping in what NyX draws, so a part
//! that scrolls is cut to its area here.

use super::act::CouncilAct;
use super::colors::{Ink, Palette};
use super::view::{Area, Button, FieldView};
use super::wrap::{Span, Wraps, cut};
use crate::scene::{Font, Label, Measure, Prim, Quad, Rect, Rgba};

/// Sizes of text, in points.
pub const BODY: f32 = 13.0;
pub const SMALL: f32 = 11.5;
pub const TITLE: f32 = 14.5;
pub const HEAD: f32 = 18.0;
pub const CODE: f32 = 12.0;
/// The height of a line, as a part of the size of its text.
const LEAD: f32 = 1.45;
/// The least that can be clicked well.
pub const TARGET: f32 = 24.0;

/// What one layout is made of. Everything is from the top left of the surface.
pub struct Sheet<'a> {
    pub m: &'a mut dyn Measure,
    pub wraps: &'a mut Wraps,
    pub pal: &'static Palette,
    pub s: f32,
    pub hair: f32,
    pub out: Vec<Prim>,
    /// Where something can be clicked, and the act in `acts`.
    pub hits: Vec<(Rect, usize)>,
    pub acts: Vec<CouncilAct>,
    pub caret: Option<Rect>,
    /// The parts that scroll, and how far each can.
    pub areas: Vec<(Area, Rect, f32)>,
}

impl Sheet<'_> {
    pub fn quad(&mut self, rect: Rect, radius: f32, color: Rgba) {
        self.out.push(Prim::Quad(Quad::fill(rect, radius, color)));
    }

    pub fn framed(&mut self, rect: Rect, radius: f32, fill: Rgba, border: Rgba) {
        self.out.push(Prim::Quad(Quad { rect, radius, fill, border, border_width: self.hair }));
    }

    pub fn width(&mut self, text: &str, font: Font, size: f32) -> f32 {
        self.m.text_width(text, font, size * self.s)
    }

    /// One line with its middle at `y`, cut with dots at `max`. How wide it is.
    pub fn line(&mut self, (x, y): (f32, f32), text: &str, font: Font, size: f32, ink: Ink, max: f32) -> f32 {
        let px = size * self.s;
        let text = cut(self.m, text, font, px, max.max(0.0));
        if text.is_empty() {
            return 0.0;
        }
        let w = self.m.text_width(&text, font, px);
        self.out.push(Prim::Label(Label { x, y, text, font, size: px, color: self.pal.ink(ink), max_width: None }));
        w
    }

    pub fn hit(&mut self, rect: Rect, act: CouncilAct) {
        let n = self.acts.iter().position(|a| *a == act).unwrap_or_else(|| {
            self.acts.push(act);
            self.acts.len() - 1
        });
        self.hits.push((rect, n));
    }

    /// How wide a button is.
    pub fn button_width(&mut self, b: &Button) -> f32 {
        let keys = if b.keys.is_empty() { 0.0 } else { self.width(b.keys, Font::Mono, 11.0) + 8.0 * self.s };
        self.width(&b.text, Font::UiMedium, 12.5) + keys + 24.0 * self.s
    }

    /// A button in `rect`, its text cut where it has no room.
    pub fn button(&mut self, rect: Rect, b: &Button) {
        let (s, pal) = (self.s, self.pal);
        let go = b.go && !b.off;
        let (fill, border, ink) = if go { (pal.you, pal.you, Ink::OnFill) } else { (pal.lift, pal.line, if b.off { Ink::Dim } else { Ink::Text }) };
        self.framed(rect, 8.0 * s, fill, border);
        let y = rect.y + rect.h / 2.0;
        let keys = if b.keys.is_empty() { 0.0 } else { self.width(b.keys, Font::Mono, 11.0) + 8.0 * s };
        let w = self.line((rect.x + 12.0 * s, y), &b.text, Font::UiMedium, 12.5, ink, rect.w - 24.0 * s - keys);
        if keys > 0.0 && w > 0.0 {
            let ink = if go { Ink::OnFill } else { Ink::Dim };
            self.line((rect.x + 20.0 * s + w, y), b.keys, Font::Mono, 11.0, ink, keys);
        }
        if !b.off {
            self.hit(rect, b.act.clone());
        }
    }

    /// Draws what `draw` lays out in a part that scrolls: `from` the top, or
    /// from the end if that is infinite. With less in it than `view` has room
    /// for it is only as high as that. Where it ends.
    pub fn scroll(&mut self, area: Area, view: Rect, from: f32, draw: impl FnOnce(&mut Pen)) -> f32 {
        if view.w <= 0.0 || view.h <= 0.0 {
            return view.y;
        }
        let s = self.s;
        let (new, end) = self.apart(view, draw);
        let view = Rect { h: view.h.min(end - view.y), ..view };
        let most = (end - view.y - view.h).max(0.0);
        // Whole pixels, so that text stays sharp.
        let up = (from.max(0.0) * s).min(most).round();
        self.take(new, -up, &view);
        if most > 0.0 {
            let (h, w) = ((view.h * view.h / (view.h + most)).max(24.0 * s).min(view.h), 3.0 * s);
            let y = view.y + (view.h - h) * up / most;
            let color = self.pal.line;
            self.quad(Rect::new(view.x + view.w - w - 2.0 * s, y, w, h), w / 2.0, color);
        }
        self.areas.push((area, view, most / s));
        view.y + view.h
    }

    /// Draws what `draw` lays out at the lower end of `view`. Where it begins.
    pub fn foot(&mut self, view: Rect, draw: impl FnOnce(&mut Pen)) -> f32 {
        if view.w <= 0.0 || view.h <= 0.0 {
            return view.y + view.h;
        }
        let (new, end) = self.apart(view, draw);
        let down = view.y + view.h - end;
        self.take(new, down, &view);
        (view.y + down).max(view.y)
    }

    /// Lays out something by itself. With where it ends.
    fn apart(&mut self, view: Rect, draw: impl FnOnce(&mut Pen)) -> (Apart, f32) {
        let before = (std::mem::take(&mut self.out), std::mem::take(&mut self.hits), self.caret.take());
        let mut pen = Pen { x: view.x, y: view.y, w: view.w, sheet: self };
        draw(&mut pen);
        let end = pen.y;
        let new = (std::mem::replace(&mut self.out, before.0), std::mem::replace(&mut self.hits, before.1), std::mem::replace(&mut self.caret, before.2));
        (new, end)
    }

    /// Takes over what was laid out by itself, as far as it is in `view`.
    fn take(&mut self, (out, hits, caret): Apart, down: f32, view: &Rect) {
        self.out.extend(out.into_iter().filter_map(|p| clipped(p, down, view)));
        for (r, n) in hits {
            if let Some(r) = meet(&Rect { y: r.y + down, ..r }, view) {
                self.hits.push((r, n));
            }
        }
        let moved = caret.map(|r| Rect { y: r.y + down, ..r });
        self.caret = moved.filter(|r| r.y >= view.y && r.y + r.h <= view.y + view.h).or(self.caret);
    }
}

type Apart = (Vec<Prim>, Vec<(Rect, usize)>, Option<Rect>);

/// What two areas share.
pub fn meet(a: &Rect, b: &Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = ((a.x + a.w).min(b.x + b.w) - x, (a.y + a.h).min(b.y + b.h) - y);
    (w > 0.0 && h > 0.0).then_some(Rect { x, y, w, h })
}

/// A piece moved down, as far as it is in `view`. A line of text shows whole or
/// not at all.
pub fn clipped(p: Prim, down: f32, view: &Rect) -> Option<Prim> {
    match p {
        Prim::Quad(q) => {
            let rect = meet(&Rect { y: q.rect.y + down, ..q.rect }, view)?;
            Some(Prim::Quad(Quad { rect, ..q }))
        }
        Prim::Label(l) => {
            let y = l.y + down;
            let in_view = y - l.size * 0.6 >= view.y && y + l.size * 0.6 <= view.y + view.h;
            in_view.then_some(Prim::Label(Label { y, ..l }))
        }
    }
}

/// Goes down a column of the sheet.
pub struct Pen<'a, 'b> {
    pub sheet: &'a mut Sheet<'b>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

impl<'b> Pen<'_, 'b> {
    pub fn s(&self) -> f32 {
        self.sheet.s
    }

    pub fn gap(&mut self, points: f32) {
        self.y += points * self.s();
    }

    /// The same column, narrower by these points.
    pub fn within<R>(&mut self, left: f32, right: f32, draw: impl FnOnce(&mut Pen<'_, 'b>) -> R) -> R {
        let s = self.s();
        let mut pen = Pen { x: self.x + left * s, y: self.y, w: (self.w - (left + right) * s).max(s), sheet: self.sheet };
        let out = draw(&mut pen);
        self.y = pen.y;
        out
    }

    /// Text in as many lines as it needs. Beyond `most` it ends with dots;
    /// true if it did.
    pub fn text(&mut self, spans: &[Span], size: f32, most: usize) -> bool {
        let px = size * self.s();
        let lead = (px * LEAD).round();
        let sheet = &mut *self.sheet;
        let lines = sheet.wraps.lines(sheet.m, spans, px, self.w);
        let more = lines.len() > most;
        for (n, line) in lines.iter().take(most).enumerate() {
            let y = self.y + lead * (n as f32 + 0.5);
            for (k, bit) in line.iter().enumerate() {
                let span = &spans[bit.span];
                let mut text = span.text[bit.range.clone()].to_owned();
                if more && n + 1 == most && k + 1 == line.len() {
                    text = cut(sheet.m, &format!("{text} …"), span.font, px, self.w - bit.x);
                }
                let color = sheet.pal.ink(span.ink);
                sheet.out.push(Prim::Label(Label { x: self.x + bit.x, y, text, font: span.font, size: px, color, max_width: None }));
            }
        }
        self.y += lead * lines.len().min(most) as f32;
        more
    }

    pub fn para(&mut self, text: &str, size: f32, ink: Ink) {
        self.text(&[Span::new(text, ink)], size, usize::MAX);
    }

    pub fn strong(&mut self, text: &str, size: f32, ink: Ink) {
        self.text(&[Span::new(text, ink).bold()], size, usize::MAX);
    }

    /// The name of a part.
    pub fn part(&mut self, text: &str) {
        self.gap(14.0);
        self.strong(text, BODY, Ink::Text);
        self.gap(4.0);
    }

    pub fn rule(&mut self) {
        let (hair, color) = (self.sheet.hair, self.sheet.pal.hair);
        self.sheet.quad(Rect::new(self.x, self.y, self.w, hair), 0.0, color);
        self.y += hair;
    }

    /// Text that does something when it is clicked.
    pub fn link(&mut self, text: &str, act: CouncilAct) {
        let s = self.s();
        let y = self.y + TARGET * s / 2.0;
        let w = self.sheet.line((self.x, y), text, Font::Ui, 12.0, Ink::Link, self.w);
        self.sheet.hit(Rect::new(self.x, self.y, w.max(TARGET * s).min(self.w), TARGET * s), act);
        self.gap(TARGET);
    }

    /// Buttons beside each other, in as many rows as they need.
    pub fn buttons(&mut self, buttons: &[Button]) {
        let s = self.s();
        let (h, gap) = (30.0 * s, 8.0 * s);
        let mut x = self.x;
        for (n, b) in buttons.iter().enumerate() {
            let w = self.sheet.button_width(b).min(self.w);
            if n > 0 && x + w > self.x + self.w + 0.5 {
                x = self.x;
                self.y += h + gap;
            }
            self.sheet.button(Rect::new(x, self.y, w, h), b);
            x += w + gap;
        }
        if !buttons.is_empty() {
            self.y += h;
        }
    }

    /// A box that can be ticked, and what it means. The words can be clicked
    /// as well.
    pub fn tick(&mut self, text: &str, about: Option<&str>, on: bool, act: Option<CouncilAct>) {
        let s = self.s();
        let (top, side) = (self.y, 16.0 * s);
        let pal = self.sheet.pal;
        self.gap(3.0);
        let square = Rect::new(self.x, self.y + 1.5 * s, side, side);
        let (fill, border) = if on { (pal.you, pal.you) } else { (pal.lift, pal.dim) };
        self.sheet.framed(square, 4.0 * s, fill, border);
        if on {
            self.sheet.line((square.x + 3.2 * s, square.y + side / 2.0), "✓", Font::UiBold, 11.0, Ink::OnFill, side);
        }
        self.within(26.0, 0.0, |p| {
            p.para(text, BODY, Ink::Text);
            if let Some(about) = about {
                p.para(about, SMALL, Ink::Dim);
            }
        });
        self.gap(3.0);
        self.y = self.y.max(top + TARGET * s);
        if let Some(act) = act {
            self.sheet.hit(Rect::new(self.x, top, self.w, self.y - top), act);
        }
    }

    /// What `draw` lays out, in a box.
    pub fn card(&mut self, fill: Rgba, border: Option<Rgba>, draw: impl FnOnce(&mut Pen<'_, 'b>)) {
        let (s, at, top) = (self.s(), self.sheet.out.len(), self.y);
        self.gap(11.0);
        self.within(14.0, 14.0, draw);
        self.gap(12.0);
        let rect = Rect::new(self.x, top, self.w, self.y - top);
        let (border, width) = border.map_or(([0.0; 4], 0.0), |b| (b, self.sheet.hair));
        self.sheet.out.insert(at, Prim::Quad(Quad { rect, radius: 10.0 * s, fill, border, border_width: width }));
    }

    /// What `draw` lays out, with a bar at its left.
    pub fn barred(&mut self, color: Rgba, dashed: bool, draw: impl FnOnce(&mut Pen<'_, 'b>)) {
        let (s, top) = (self.s(), self.y);
        self.within(12.0, 0.0, draw);
        let (mut y, step) = (top, if dashed { 5.0 * s } else { self.y - top });
        while y < self.y && step > 0.0 {
            self.sheet.quad(Rect::new(self.x, y, 2.5 * s, step.min(self.y - y)), 0.0, color);
            y += step + 4.0 * s;
        }
    }

    /// Output as it came, cut at the width.
    pub fn code(&mut self, text: &str, most: usize) {
        let lead = (CODE * self.s() * LEAD).round();
        let ground = self.sheet.pal.sealed;
        self.card(ground, None, |p| {
            for line in text.lines().take(most) {
                let line = line.replace('\t', "    ");
                p.sheet.line((p.x, p.y + lead / 2.0), &line, Font::Mono, CODE, Ink::Text, p.w);
                p.y += lead;
            }
        });
    }

    /// Beside each other: each of `cells` in its part of the width, which are
    /// shares of it. They end where the longest ends.
    pub fn columns(&mut self, shares: &[f32], mut cell: impl FnMut(usize, &mut Pen<'_, 'b>)) {
        let (gap, top, mut x, mut end) = (14.0 * self.s(), self.y, self.x, self.y);
        let room = self.w - gap * (shares.len().saturating_sub(1)) as f32;
        let all: f32 = shares.iter().sum();
        for (n, share) in shares.iter().enumerate() {
            let w = (room * share / all).max(1.0);
            let mut pen = Pen { x, y: top, w, sheet: self.sheet };
            cell(n, &mut pen);
            end = end.max(pen.y);
            x += w + gap;
        }
        self.y = end;
    }

    /// A text field, with who gets it and its button.
    pub fn field(&mut self, f: &FieldView) {
        super::field::draw(self, f);
    }
}
