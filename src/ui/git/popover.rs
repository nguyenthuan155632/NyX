//! A popover: a menu or picker that floats over the page, anchored under
//! the button that opened it (above it near the panel's bottom, shifted
//! to stay in the panel), on an opaque surface-2 body with a 1 pt border,
//! corners of 8 and a soft shadow. It pushes nothing down; its entries
//! hit as the screen's controls, its body as `Hit::GitPopover`.

use super::widgets::{self, BORDER, DANGER, DIM, DIM_RAISED, HOVER, MINT, SELECTED, SELECTED_BORDER, SURFACE_2, TEXT, framed, quad, text, text_cut};
use super::{Span, Tone};
use crate::scene::{Font, Prim, Rect};
use crate::ui::{Hit, Ui};

/// What a popover holds, as plain data.
#[derive(Clone, Debug, PartialEq)]
pub struct Popover {
    /// The control it opens from: it is drawn under that hit's rect (or
    /// over it, where there is no room under it).
    pub anchor: Hit,
    pub rows: Vec<PopRow>,
    /// The least width it takes, in points.
    pub width: f32,
}

/// A line of a popover.
#[derive(Clone, Debug, PartialEq)]
pub enum PopRow {
    /// An entry: its label; a keycap at its right; why it is off, dim
    /// after the label; lit (the keys' selection); red (destructive);
    /// a mint ✓ before it (the current one); what a click on it is.
    Item { label: String, keys: Option<String>, note: Option<String>, selected: bool, off: bool, danger: bool, current: bool, hit: Hit },
    /// A line of words ("Ask: ada▏").
    Text(Vec<Span>),
    /// Reaction pills, as many a line as fit: the emoji, whether the
    /// viewer gave it, its key, its hit.
    Reactions(Vec<(String, bool, String, Hit)>),
}

/// Heights, in points.
const ITEM_H: f32 = 28.0;
const TEXT_H: f32 = 26.0;
const PILLS_H: f32 = 32.0;
const PAD: f32 = 4.0;
/// Room kept between the popover and the panel's edges.
const EDGE: f32 = 8.0;
/// Room between the anchor and the popover.
const GAP: f32 = 4.0;
const RADIUS: f32 = 8.0;
const PILL_GAP: f32 = 6.0;

/// Width of a reaction pill with its keycap.
fn pill_w(ui: &mut Ui, emoji: &str, key: &str) -> f32 {
    let s = ui.s;
    8.0 * s + ui.width(emoji, Font::Ui, 13.0 * s) + 5.0 * s + widgets::keycap_width(ui, key) + 8.0 * s
}

/// Pills on each line of a `w` wide popover.
fn per_line(ui: &mut Ui, pills: &[(String, bool, String, Hit)], w: f32) -> usize {
    let s = ui.s;
    let mut at = 0.0;
    let mut n = 0;
    for (e, _, k, _) in pills {
        let pw = pill_w(ui, e, k);
        if n > 0 && at + pw > w - 2.0 * PAD * s - 4.0 * s {
            break;
        }
        at += pw + PILL_GAP * s;
        n += 1;
    }
    n.max(1)
}

/// The width the rows want, in pixels.
fn wanted(ui: &mut Ui, p: &Popover) -> f32 {
    let s = ui.s;
    let mut w: f32 = p.width * s;
    for r in &p.rows {
        let rw = match r {
            PopRow::Item { label, keys, note, .. } => {
                let mut x = 2.0 * 10.0 * s + 18.0 * s + ui.width(label, Font::UiMedium, 12.5 * s);
                if let Some(k) = keys {
                    x += 16.0 * s + widgets::keycap_width(ui, k);
                }
                if let Some(n) = note {
                    x += 10.0 * s + ui.width(n, Font::Ui, 12.0 * s).min(240.0 * s);
                }
                x
            }
            PopRow::Text(sps) => 20.0 * s + sps.iter().map(|sp| ui.width(&sp.text, if sp.mono { Font::Mono } else { Font::Ui }, 12.5 * s)).sum::<f32>(),
            // Four pills a line at most.
            PopRow::Reactions(ps) => 2.0 * PAD * s + 4.0 * s + ps.iter().take(4).map(|(e, _, k, _)| pill_w(ui, e, k) + PILL_GAP * s).sum::<f32>(),
        };
        w = w.max(rw);
    }
    w
}

/// Height of row `r` in a `w` (pixels) wide popover, in pixels.
fn row_h(ui: &mut Ui, r: &PopRow, w: f32) -> f32 {
    let s = ui.s;
    match r {
        PopRow::Item { .. } => ITEM_H * s,
        PopRow::Text(_) => TEXT_H * s,
        PopRow::Reactions(ps) => {
            let n = per_line(ui, ps, w);
            ps.len().div_ceil(n).max(1) as f32 * PILLS_H * s
        }
    }
}

/// Where a popover of `size` goes for an anchor at `a`, inside `bounds`:
/// under the anchor, its left edge on the anchor's (its right edge on the
/// anchor's where that keeps it in); over the anchor where it does not
/// fit under it and does over it; else shifted up to fit.
pub fn place(a: Rect, (w, h): (f32, f32), bounds: Rect, s: f32) -> Rect {
    let (lo, hi) = (bounds.x + EDGE * s, bounds.x + bounds.w - EDGE * s);
    let w = w.min((hi - lo).max(0.0));
    let mut x = a.x;
    if x + w > hi {
        x = a.x + a.w - w;
    }
    x = x.clamp(lo, (hi - w).max(lo));
    let (top, bottom) = (bounds.y + EDGE * s, bounds.y + bounds.h - EDGE * s);
    let under = a.y + a.h + GAP * s;
    let over = a.y - GAP * s - h;
    let y = if under + h <= bottom {
        under
    } else if over >= top {
        over
    } else {
        (bottom - h).max(top)
    };
    Rect::new(x, y, w, h.min(bottom - top))
}

/// A soft shadow under `r`: faint rounded quads growing outwards (the
/// renderer has no blur).
fn shadow(out: &mut Vec<Prim>, r: Rect, s: f32) {
    for k in 0..4 {
        let g = (1.0 + 3.0 * k as f32) * s;
        let sr = Rect::new(r.x - g, r.y + 3.0 * s - g * 0.5, r.w + 2.0 * g, r.h + g * 1.5);
        quad(out, sr, RADIUS * s + g, [0.0, 0.0, 0.0, 0.09]);
    }
}

/// Draw `p` over what is drawn, inside `bounds`: its rect, or None when
/// its anchor is not drawn and it has nowhere to go.
pub(in crate::ui) fn draw(ui: &mut Ui, out: &mut Vec<Prim>, bounds: Rect, p: &Popover) -> Option<Rect> {
    let (s, hair) = (ui.s, ui.hair);
    if p.rows.is_empty() || bounds.w <= 0.0 || bounds.h <= 0.0 {
        return None;
    }
    // Where its button is; scrolled out of view, the top right of the
    // page.
    let anchor = ui.hits.iter().rev().find(|(_, h)| *h == p.anchor).map(|(r, _)| *r).unwrap_or_else(|| Rect::new(bounds.x + bounds.w - EDGE * s, bounds.y, 0.0, 0.0));
    let w = wanted(ui, p).min(bounds.w - 2.0 * EDGE * s).max(0.0);
    let heights: Vec<f32> = p.rows.iter().map(|r| row_h(ui, r, w)).collect();
    let h = heights.iter().sum::<f32>() + 2.0 * PAD * s;
    let r = place(anchor, (w, h), bounds, s);
    shadow(out, r, s);
    framed(out, r, RADIUS * s, SURFACE_2, BORDER, hair);
    ui.hits.push((r, Hit::GitPopover));
    let mut y = r.y + PAD * s;
    for (row, rh) in p.rows.iter().zip(heights) {
        // Rows past its bottom (a very short panel) are left out.
        if y + rh > r.y + r.h + 0.5 {
            break;
        }
        let rr = Rect::new(r.x + PAD * s, y, r.w - 2.0 * PAD * s, rh);
        draw_row(ui, out, rr, row);
        y += rh;
    }
    Some(r)
}

fn draw_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &PopRow) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    match row {
        PopRow::Item { label, keys, note, selected, off, danger, current, hit } => {
            let hov = ui.hover == *hit && !*off;
            if *selected && !*off {
                quad(out, r, 6.0 * s, HOVER);
                quad(out, Rect::new(r.x, r.y + 5.0 * s, widgets::SELECTION_BAR * s, r.h - 10.0 * s), 1.0 * s, MINT);
            } else if hov {
                quad(out, r, 6.0 * s, HOVER);
            }
            ui.hits.push((r, *hit));
            let color = if *off {
                widgets::DISABLED
            } else if *danger {
                DANGER
            } else {
                TEXT
            };
            let x = r.x + 10.0 * s;
            if *current {
                text(out, x, cy, "✓", (Font::UiMedium, 12.5 * s, MINT), None);
            }
            let x = x + 18.0 * s;
            let mut end = r.x + r.w - 10.0 * s;
            if let Some(k) = keys {
                let kw = widgets::keycap_width(ui, k);
                if end - kw > x + 40.0 * s {
                    widgets::keycap(ui, out, end - kw, cy, k, if *off { widgets::DISABLED } else { DIM });
                    end -= kw + 10.0 * s;
                }
            }
            let at = x + text_cut(ui, out, x, cy, label, (Font::UiMedium, 12.5 * s, color), (end - x).max(0.0)) + 10.0 * s;
            if let Some(n) = note
                && end - at > 8.0 * s
            {
                text_cut(ui, out, at, cy, n, (Font::Ui, 12.0 * s, DIM), end - at);
            }
        }
        PopRow::Text(sps) => {
            let mut x = r.x + 10.0 * s;
            let end = r.x + r.w - 10.0 * s;
            for sp in sps {
                if end - x <= 4.0 * s {
                    break;
                }
                let font = if sp.mono { Font::Mono } else { Font::Ui };
                let c = if sp.tone == Tone::Text { TEXT } else { widgets::tone(sp.tone) };
                x += text_cut(ui, out, x, cy, &sp.text, (font, 12.5 * s, c), end - x);
            }
        }
        PopRow::Reactions(ps) => {
            let n = per_line(ui, ps, r.w + 2.0 * PAD * s);
            for (line, chunk) in ps.chunks(n).enumerate() {
                let cy = r.y + (line as f32 + 0.5) * PILLS_H * s;
                let mut x = r.x + 6.0 * s;
                for (emoji, mine, key, hit) in chunk {
                    let w = pill_w(ui, emoji, key);
                    let pr = Rect::new(x, cy - widgets::PILL_H * s / 2.0 - 2.0 * s, w, widgets::PILL_H * s + 4.0 * s);
                    let hov = ui.hover == *hit;
                    let (fill, border) = if *mine { (SELECTED, SELECTED_BORDER) } else { (if hov { HOVER } else { [0.0; 4] }, BORDER) };
                    framed(out, pr, pr.h / 2.0, fill, border, hair);
                    text(out, x + 8.0 * s, cy, emoji.clone(), (Font::Ui, 13.0 * s, TEXT), None);
                    let kx = x + 8.0 * s + ui.width(emoji, Font::Ui, 13.0 * s) + 5.0 * s;
                    widgets::keycap(ui, out, kx, cy, key, DIM_RAISED);
                    ui.hits.push((pr, *hit));
                    x += w + PILL_GAP * s;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::FakeMeasure as Fake;

    fn ui(m: &mut Fake) -> Ui<'_> {
        Ui { s: 1.0, hair: 1.0, hover: Hit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
    }

    fn item(label: &str, code: u32) -> PopRow {
        PopRow::Item { label: label.into(), keys: None, note: None, selected: false, off: false, danger: false, current: false, hit: Hit::GitItem(code) }
    }

    /// Under its button; over it near the bottom; shifted in at the right
    /// edge; never out of the bounds.
    #[test]
    fn it_stays_by_its_button_and_in_the_panel() {
        let bounds = Rect::new(0.0, 0.0, 400.0, 600.0);
        let r = place(Rect::new(100.0, 50.0, 30.0, 24.0), (200.0, 120.0), bounds, 1.0);
        assert_eq!((r.x, r.y), (100.0, 78.0), "under it, left edges together");
        let r = place(Rect::new(100.0, 540.0, 30.0, 24.0), (200.0, 120.0), bounds, 1.0);
        assert!(r.y + r.h <= 540.0, "over it near the bottom: {r:?}");
        let r = place(Rect::new(360.0, 50.0, 30.0, 24.0), (200.0, 120.0), bounds, 1.0);
        assert!(r.x + r.w <= 392.0 + 0.01 && r.x >= 8.0, "shifted in: {r:?}");
        let r = place(Rect::new(100.0, 300.0, 30.0, 24.0), (200.0, 590.0), bounds, 1.0);
        assert!(r.y >= 8.0 && r.y + r.h <= 592.0 + 0.01, "too tall: fit to the bounds: {r:?}");
    }

    /// Its entries take their clicks, over what is under it; its body
    /// swallows the rest; it is drawn opaque.
    #[test]
    fn its_entries_lie_over_the_page() {
        let mut m = Fake;
        let mut u = ui(&mut m);
        let mut out = Vec::new();
        let button = Rect::new(300.0, 20.0, 30.0, 24.0);
        u.hits.push((Rect::new(0.0, 0.0, 400.0, 600.0), Hit::GitRow(0)));
        u.hits.push((button, Hit::GitAction(16)));
        let p = Popover { anchor: Hit::GitAction(16), rows: vec![item("Edit title", 1), item("Close", 2)], width: 180.0 };
        let r = draw(&mut u, &mut out, Rect::new(0.0, 0.0, 400.0, 600.0), &p).expect("drawn");
        assert!(r.y >= button.y + button.h, "under its button");
        assert!(out.iter().any(|q| matches!(q, Prim::Quad(q) if q.rect == r && q.fill == SURFACE_2 && q.border_width > 0.0)));
        let l = crate::ui::Layout { watermark: None, under: Vec::new(), over: out, hits: u.hits, fill_track: Rect::default(), blur_track: Rect::default(), tab_scroll: 0, workers_room: 0.0, caret: None, pilot_rows: None, pilot_pages: Vec::new() };
        let entry = l.hits.iter().find(|(_, h)| *h == Hit::GitItem(2)).unwrap().0;
        assert_eq!(l.hit(entry.x + entry.w / 2.0, entry.y + entry.h / 2.0), Hit::GitItem(2));
        assert_eq!(l.hit(r.x + 1.0, r.y + 1.0), Hit::GitPopover);
    }
}
