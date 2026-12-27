//! The Git panel's shared pieces: each a function from data and a place to
//! primitives (and hits). Every screen builds from these, so a keycap or
//! a chip looks the same wherever it is. Sizes are the design's points,
//! times the scale at use; colours are the design's tokens, the same in
//! every theme, as the sidebar's menu does.

use super::{
    BannerView, ButtonKind, ButtonView, ChipStyle, ChipView, DialogView, Icon, Inline, InputView, Lead, NoticeView, OneLine, Span, Status, Tone,
};
use crate::gitpanel::{BANNER, Control};
use crate::scene::{Font, Label, Prim, Quad, Rect, Rgba, rgb};
use crate::ui::{Hit, Ui, ellipsize};

pub const WINDOW: Rgba = rgb(0x0E0F13, 1.0);
pub const SURFACE_1: Rgba = rgb(0x1F222B, 1.0);
pub const SURFACE_2: Rgba = rgb(0x2A2D36, 1.0);
pub const BORDER: Rgba = rgb(0x343845, 1.0);
pub const HOVER: Rgba = rgb(0x2F3440, 1.0);
pub const TEXT: Rgba = rgb(0xD4D7E0, 1.0);
pub const TEXT_2: Rgba = rgb(0xC9CDD8, 1.0);
pub const DIM: Rgba = rgb(0x8D93A3, 1.0);
/// A disabled button's words: the dim grey at 60%.
pub const DISABLED: Rgba = rgb(0x8D93A3, 0.6);
/// A disabled button's border: the border at half.
pub const DISABLED_BORDER: Rgba = rgb(0x343845, 0.5);
/// Dim text on surface-2, hover and diff fills, where plain dim is too faint.
pub const DIM_RAISED: Rgba = rgb(0xA3A9B8, 1.0);
/// Dim text in a selected row.
pub const DIM_SELECTED: Rgba = rgb(0xB0B5C2, 1.0);
pub const MINT: Rgba = rgb(0x7FD6B0, 1.0);
pub const SELECTED: Rgba = rgb(0x2F4A40, 1.0);
pub const SELECTED_BORDER: Rgba = rgb(0x4F8A74, 1.0);
pub const DANGER: Rgba = rgb(0xFF8A7A, 1.0);
pub const DANGER_FILL: Rgba = rgb(0x3D2429, 1.0);
pub const DANGER_BORDER: Rgba = rgb(0x6B3A42, 1.0);
pub const ORANGE: Rgba = rgb(0xE8956B, 1.0);
pub const PURPLE: Rgba = rgb(0xB59CF0, 1.0);
pub const AMBER: Rgba = rgb(0xF0C674, 1.0);
pub const AMBER_FILL: Rgba = rgb(0x2E2A20, 1.0);
pub const AMBER_BORDER: Rgba = rgb(0x5C5030, 1.0);
pub const BLUE: Rgba = rgb(0x8AB4F8, 1.0);
/// Flat, no blur, behind dialogs.
pub const SCRIM: Rgba = rgb(0x0E0F13, 0.72);
const NONE: Rgba = [0.0; 4];

/// Where a row's drawing starts: the prims and the hits so far, for
/// `clip_band` to cut what the row adds.
pub(in crate::ui) fn mark(ui: &Ui, out: &[Prim]) -> (usize, usize) {
    (out.len(), ui.hits.len())
}

/// What was drawn into `out` and the hits pushed since `from` (`mark`),
/// cut to the band from `lo` to `hi` (pixels), so a row only partly in a
/// list shows the part of it that is in it rather than nothing (the
/// renderer cannot clip). A line of text is kept only whole. The row's
/// structure (its fills, cards and boxes: as wide as most of it, or as
/// tall) is cut, a rounded quad keeping its corners at the cut; anything
/// smaller (a pill, a button, a keycap, a link's underline, a focus ring)
/// goes whole or not at all, and goes with a line of text that is left
/// out over it, so nothing is left at an edge that reads as a stray pill
/// or line. A hit is kept where it is in the band, a small one only whole.
/// The caret goes with the text it is in.
pub(in crate::ui) fn clip_band(ui: &mut Ui, out: &mut Vec<Prim>, from: (usize, usize), lo: f32, hi: f32) {
    let tail: Vec<Prim> = out.drain(from.0.min(out.len())..).collect();
    let hits: Vec<(Rect, Hit)> = ui.hits.drain(from.1.min(ui.hits.len())..).collect();
    // The row's size: its widest and tallest quad or hit (its own hit
    // spans it).
    let (mut widest, mut tallest) = (0.0f32, 0.0f32);
    for r in tail.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q.rect) } else { None }).chain(hits.iter().map(|h| h.0)) {
        widest = widest.max(r.w);
        tallest = tallest.max(r.h);
    }
    let structural = |r: &Rect| r.w >= widest * 0.6 || r.h >= tallest * 0.9;
    // The lines of text left out, where they were.
    let mut gone: Vec<Rect> = Vec::new();
    for p in &tail {
        if let Prim::Label(l) = p {
            let half = l.size * 0.55;
            if l.y - half < lo - 0.5 || l.y + half > hi + 0.5 {
                let w = ui.width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                gone.push(Rect::new(l.x - 4.0 * ui.s, l.y - l.size, w + 8.0 * ui.s, 2.0 * l.size));
            }
        }
    }
    let over_gone = |r: &Rect| gone.iter().any(|g| r.x < g.x + g.w && g.x < r.x + r.w && r.y < g.y + g.h && g.y < r.y + r.h);
    for p in tail {
        match p {
            Prim::Quad(mut q) => {
                let (a, b) = (q.rect.y.max(lo), (q.rect.y + q.rect.h).min(hi));
                if b - a <= 0.01 {
                    continue;
                }
                let cut = a > q.rect.y + 0.01 || b < q.rect.y + q.rect.h - 0.01;
                if !structural(&q.rect) && (cut || over_gone(&q.rect)) {
                    continue;
                }
                if cut {
                    q.rect.y = a;
                    q.rect.h = b - a;
                    q.radius = q.radius.min(q.rect.h / 2.0);
                }
                out.push(Prim::Quad(q));
            }
            Prim::Label(l) => {
                let half = l.size * 0.55;
                if l.y - half >= lo - 0.5 && l.y + half <= hi + 0.5 {
                    out.push(Prim::Label(l));
                }
            }
        }
    }
    for (r, h) in hits {
        let (a, b) = (r.y.max(lo), (r.y + r.h).min(hi));
        let cut = a > r.y + 0.01 || b < r.y + r.h - 0.01;
        if b - a > 0.5 && !(cut && !structural(&r)) {
            ui.hits.push((Rect { y: a, h: b - a, ..r }, h));
        }
    }
    if ui.caret.is_some_and(|c| c.y < lo - 0.5 || c.y + c.h > hi + 0.5) {
        ui.caret = None;
    }
}

pub fn tone(t: Tone) -> Rgba {
    match t {
        Tone::Text => TEXT,
        Tone::Text2 => TEXT_2,
        Tone::Dim => DIM,
        Tone::Mint => MINT,
        Tone::Danger => DANGER,
        Tone::Orange => ORANGE,
        Tone::Purple => PURPLE,
        Tone::Amber => AMBER,
        Tone::Blue => BLUE,
    }
}

/// The border of a word chip in `t`: the colour, darkened towards the
/// panel, as the design's chips have it.
fn tone_border(t: Tone) -> Rgba {
    match t {
        Tone::Mint => SELECTED_BORDER,
        Tone::Danger => DANGER_BORDER,
        Tone::Orange => rgb(0x5C4030, 1.0),
        Tone::Blue => rgb(0x3B4A66, 1.0),
        Tone::Amber => AMBER_BORDER,
        Tone::Purple => rgb(0x4A3F66, 1.0),
        _ => BORDER,
    }
}

pub fn quad(out: &mut Vec<Prim>, rect: Rect, radius: f32, fill: Rgba) {
    out.push(Prim::Quad(Quad::fill(rect, radius, fill)));
}

pub fn framed(out: &mut Vec<Prim>, rect: Rect, radius: f32, fill: Rgba, border: Rgba, width: f32) {
    out.push(Prim::Quad(Quad { rect, radius, fill, border, border_width: width }));
}

/// Font, size and colour of a label.
pub type Style = (Font, f32, Rgba);

pub fn text(out: &mut Vec<Prim>, x: f32, cy: f32, text: impl Into<String>, style: Style, max: Option<f32>) {
    let (font, size, color) = style;
    out.push(Prim::Label(Label { x, y: cy, text: text.into(), font, size, color, max_width: max.map(|m| m.max(0.0)) }));
}

/// `text` cut with "…" to `max`, drawn at (`x`, `cy`); its width.
pub(in crate::ui) fn text_cut(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, t: &str, style: Style, max: f32) -> f32 {
    let (font, size, _) = style;
    let shown = ellipsize(ui, t, font, size, max.max(0.0));
    let w = ui.width(&shown, font, size).min(max.max(0.0));
    text(out, x, cy, shown, style, Some(max));
    w
}

// Keycaps -------------------------------------------------------------------

const KEYCAP_H: f32 = 20.0;
const KEYCAP_SIZE: f32 = 11.0;

/// Width of a keycap holding `keys` ("⌘K", "Esc").
pub(in crate::ui) fn keycap_width(ui: &mut Ui, keys: &str) -> f32 {
    let s = ui.s;
    (ui.width(keys, Font::Mono, KEYCAP_SIZE * s) + 10.0 * s).max(KEYCAP_H * s)
}

/// A 20pt keycap: the window's colour, a 1pt border, 5pt corners, the
/// keys in the mono font. Left edge at `x`, centred on `cy`; its width.
pub(in crate::ui) fn keycap(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, keys: &str, color: Rgba) -> f32 {
    let (s, hair) = (ui.s, ui.hair);
    let w = keycap_width(ui, keys);
    let r = Rect::new(x, cy - KEYCAP_H * s / 2.0, w, KEYCAP_H * s);
    framed(out, r, 5.0 * s, WINDOW, BORDER, hair);
    let tw = ui.width(keys, Font::Mono, KEYCAP_SIZE * s);
    text(out, x + (w - tw) / 2.0, cy, keys, (Font::Mono, KEYCAP_SIZE * s, color), None);
    w
}

/// Keycaps side by side, 3pt apart (`g` `o`); their width.
pub(in crate::ui) fn keycaps(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, keys: &[String], color: Rgba) -> f32 {
    let mut at = x;
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            at += 3.0 * ui.s;
        }
        at += keycap(ui, out, at, cy, k, color);
    }
    at - x
}

pub(in crate::ui) fn keycaps_width(ui: &mut Ui, keys: &[String]) -> f32 {
    let gaps = keys.len().saturating_sub(1) as f32 * 3.0 * ui.s;
    keys.iter().map(|k| keycap_width(ui, k)).sum::<f32>() + gaps
}

// Chips ---------------------------------------------------------------------

const CHIP_H: f32 = 20.0;
const CHIP_SIZE: f32 = 11.0;

fn chip_font(c: &ChipView) -> Font {
    if c.mono { Font::Mono } else { Font::UiMedium }
}

/// Width of a chip: 9pt padding, its icon, its text, its count and keycap.
pub(in crate::ui) fn chip_width(ui: &mut Ui, c: &ChipView) -> f32 {
    let s = ui.s;
    if c.style == ChipStyle::Pill {
        return pill_width(ui, &c.text) + if c.icon.is_some() { 15.0 * s } else { 0.0 };
    }
    let mut w = 18.0 * s + ui.width(&c.text, chip_font(c), CHIP_SIZE * s);
    if c.icon.is_some() {
        w += 18.0 * s;
    }
    if let Some(n) = &c.count {
        w += 6.0 * s + ui.width(n, Font::Mono, CHIP_SIZE * s);
    }
    if let Some(k) = &c.keys {
        w += 6.0 * s + keycap_width(ui, k) - 3.0 * s;
    }
    w
}

/// A pill: plain (on the panel), selected (mint), dashed (draft, stale),
/// or a word in a colour with a border of it. Left edge at `x`; its rect.
pub(in crate::ui) fn chip(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, c: &ChipView) -> Rect {
    let (s, hair) = (ui.s, ui.hair);
    if c.style == ChipStyle::Pill {
        let (w, h) = (chip_width(ui, c), PILL_H * s);
        let r = Rect::new(x, cy - h / 2.0, w, h);
        let color = tone(c.tone);
        framed(out, r, 10.0 * s, NONE, tone_border(c.tone), hair);
        let mut at = x + PILL_PAD * s;
        if let Some(i) = c.icon {
            icon(out, i, at - 2.0 * s, cy - 6.0 * s, 12.0 * s, color);
            at += 13.0 * s;
        }
        text(out, at, cy, c.text.clone(), (Font::UiMedium, PILL_TEXT * s, color), None);
        return r;
    }
    let h = if c.keys.is_some() { 28.0 * s } else { CHIP_H * s };
    let w = chip_width(ui, c);
    let r = Rect::new(x, cy - h / 2.0, w, h);
    let color = tone(c.tone);
    let (fill, border, color) = match c.style {
        ChipStyle::Plain => (SURFACE_1, BORDER, color),
        ChipStyle::Selected => (SELECTED, SELECTED_BORDER, MINT),
        ChipStyle::Word | ChipStyle::Pill => (NONE, tone_border(c.tone), color),
        ChipStyle::Danger => (DANGER_FILL, DANGER_BORDER, DANGER),
        ChipStyle::Dashed => (NONE, NONE, DIM),
    };
    if c.style == ChipStyle::Dashed {
        dashed_pill(out, r, BORDER, hair, s);
    } else {
        framed(out, r, h / 2.0, fill, border, hair);
    }
    let mut at = x + 9.0 * s;
    if let Some(i) = c.icon {
        icon(out, i, at, cy - 6.5 * s, 13.0 * s, color);
        at += 18.0 * s;
    }
    let font = chip_font(c);
    let size = CHIP_SIZE * s;
    text(out, at, cy, c.text.clone(), (font, size, color), None);
    at += ui.width(&c.text, font, size);
    if let Some(n) = &c.count {
        at += 6.0 * s;
        let nc = if c.style == ChipStyle::Selected { MINT } else { DIM };
        text(out, at, cy, n.clone(), (Font::Mono, size, nc), None);
        at += ui.width(n, Font::Mono, size);
    }
    if let Some(k) = &c.keys {
        keycap(ui, out, at + 6.0 * s, cy, k, DIM);
    }
    r
}

// The panel's spacing and sizes -------------------------------------------------

/// The spacing step between sections (the steps are 4, 8, 12, 16, 24).
pub const SPACE_XL: f32 = 24.0;

/// A state pill: a 1 pt border in its tone (the tone's border colour),
/// corners of 10, 2 × 8 pt of padding, 12 pt text. The room after one
/// inline is `PILL_AFTER`.
pub const PILL_H: f32 = 18.0;
pub const PILL_PAD: f32 = 8.0;
pub const PILL_TEXT: f32 = 11.5;
pub const PILL_AFTER: f32 = 6.0;

/// Inline code: the mono font at this much of the text's size, on a
/// surface-2 chip with no border, 4 × 1 pt of padding, corners of 4; the
/// chip is never taller than the line, so lines keep their spacing.
pub const CODE_EM: f32 = 0.85;
pub const CODE_PAD_X: f32 = 4.0;
pub const CODE_PAD_Y: f32 = 1.0;
pub const CODE_RADIUS: f32 = 4.0;

/// Height of an inline code chip whose text is `size` (pixels) at scale `s`.
pub fn code_chip_h(size: f32, s: f32) -> f32 {
    size + 2.0 * CODE_PAD_Y * s + 2.0 * s
}

/// Width of a pill with `t`.
pub(in crate::ui) fn pill_width(ui: &mut Ui, t: &str) -> f32 {
    2.0 * PILL_PAD * ui.s + ui.width(t, Font::UiMedium, PILL_TEXT * ui.s)
}

/// A pill with `t` in `tone`, left edge at `x`, centred on `cy`; its width.
pub(in crate::ui) fn pill(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, t: &str, tn: Tone) -> f32 {
    let (s, hair) = (ui.s, ui.hair);
    let w = pill_width(ui, t);
    let h = PILL_H * s;
    let color = tone(tn);
    framed(out, Rect::new(x, cy - h / 2.0, w, h), 10.0 * s, NONE, tone_border(tn), hair);
    text(out, x + PILL_PAD * s, cy, t, (Font::UiMedium, PILL_TEXT * s, color), None);
    w
}

/// A branch's chip (a pull request's base and head): its name in the mono
/// font in blue on surface-2, corners of 6, no border; cut in its middle
/// to `max`. Left edge at `x`; its width.
pub(in crate::ui) fn branch_chip(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, name: &str, max: f32) -> f32 {
    let s = ui.s;
    let (size, pad, h) = (11.5 * s, 6.0 * s, 20.0 * s);
    if max <= 2.0 * pad + 8.0 * s {
        return 0.0;
    }
    let shown = cut_middle_keep(ui, name, Font::Mono, size, max - 2.0 * pad, CHIP_KEEP);
    let w = ui.width(&shown, Font::Mono, size).min(max - 2.0 * pad) + 2.0 * pad;
    quad(out, Rect::new(x, cy - h / 2.0, w, h), 6.0 * s, SURFACE_2);
    text(out, x + pad, cy, shown, (Font::Mono, size, BLUE), None);
    w
}

/// Characters of each end a branch chip keeps before cutting into them.
pub const CHIP_KEEP: usize = 12;

/// Width of `name`'s branch chip, uncut.
pub(in crate::ui) fn branch_chip_width(ui: &mut Ui, name: &str) -> f32 {
    ui.width(name, Font::Mono, 11.5 * ui.s) + 12.0 * ui.s
}

/// A counter pill (a filter's count): surface-2, corners of 10, no border.
pub(in crate::ui) fn counter_width(ui: &mut Ui, n: &str) -> f32 {
    12.0 * ui.s + ui.width(n, Font::Mono, 11.0 * ui.s)
}

pub(in crate::ui) fn counter(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, n: &str, color: Rgba) -> f32 {
    let s = ui.s;
    let w = counter_width(ui, n);
    quad(out, Rect::new(x, cy - 9.0 * s, w, 18.0 * s), 9.0 * s, SURFACE_2);
    text(out, x + 6.0 * s, cy, n, (Font::Mono, 11.0 * s, color), None);
    w
}

/// `t` cut in its middle with "…" to `max`: a path keeps its last part
/// (the file name, a branch's last word) and as much of its start as
/// fits; one with no "/" keeps its end's last third. Where the last part
/// does not fit, the start stays too ("feature/…-abseil"): at least
/// `CUT_KEEP` characters of each end (`cut_middle_keep`).
pub(in crate::ui) fn cut_middle(ui: &mut Ui, t: &str, font: Font, size: f32, max: f32) -> String {
    cut_middle_keep(ui, t, font, size, max, CUT_KEEP)
}

/// Characters of each end a middle cut keeps before cutting into them.
pub const CUT_KEEP: usize = 8;

/// `cut_middle`, keeping at least `keep` characters of each end (fewer
/// only where even that does not fit), never a cut at the front alone.
pub(in crate::ui) fn cut_middle_keep(ui: &mut Ui, t: &str, font: Font, size: f32, max: f32, keep: usize) -> String {
    if ui.width(t, font, size) <= max {
        return t.to_string();
    }
    let chars: Vec<char> = t.chars().collect();
    let n = chars.len();
    let tail_from = match t.rfind('/') {
        Some(i) if i > 0 => t[..i].chars().count(),
        _ => n - n / 3,
    };
    let cut = |head: usize, tail: usize| -> String { chars[..head].iter().copied().chain(std::iter::once('…')).chain(chars[n - tail..].iter().copied()).collect() };
    let fits = |ui: &mut Ui, s: &str| ui.width(s, font, size) <= max;
    // The last part whole, and the most of the start that fits with it.
    if fits(ui, &cut(keep.min(tail_from), n - tail_from)) {
        let (mut lo, mut hi) = (keep.min(tail_from), tail_from);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if fits(ui, &cut(mid, n - tail_from)) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        return cut(lo, n - tail_from);
    }
    // The start (a path's first part, "feature/", when short, else
    // `keep` characters), and the most of the end that fits.
    let first = match t.find('/') {
        Some(i) if i > 0 && t[..=i].chars().count() <= keep + 4 => t[..=i].chars().count(),
        _ => keep,
    }
    .min(n / 2);
    let most = n - first;
    if fits(ui, &cut(first, keep.min(most))) {
        let (mut lo, mut hi) = (keep.min(most), most);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if fits(ui, &cut(first, mid)) {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        return cut(first, lo);
    }
    // Narrower still: as much of each end, alike.
    let (mut lo, mut hi) = (0, n / 2);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(ui, &cut(mid, mid)) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 && !fits(ui, "…") { String::new() } else { cut(lo, lo) }
}

/// A pill's outline in dashes: straight dashes along the top and bottom,
/// dots round the ends (quads cannot dash a border).
fn dashed_pill(out: &mut Vec<Prim>, r: Rect, c: Rgba, hair: f32, s: f32) {
    let rad = r.h / 2.0;
    let (dash, gap) = (3.0 * s, 2.0 * s);
    let mut x = r.x + rad;
    while x < r.x + r.w - rad {
        let w = dash.min(r.x + r.w - rad - x);
        quad(out, Rect::new(x, r.y, w, hair), 0.0, c);
        quad(out, Rect::new(x, r.y + r.h - hair, w, hair), 0.0, c);
        x += dash + gap;
    }
    let steps = ((std::f32::consts::PI * rad) / (dash + gap)).floor().max(2.0) as usize;
    for k in 0..=steps {
        let a = std::f32::consts::PI * k as f32 / steps as f32;
        let (dx, dy) = ((rad - hair / 2.0) * a.sin(), (rad - hair / 2.0) * a.cos());
        for (cx, sign) in [(r.x + rad, -1.0), (r.x + r.w - rad, 1.0)] {
            let (px, py) = (cx + sign * dx, r.y + rad - dy);
            quad(out, Rect::new(px - hair / 2.0, py - hair / 2.0, hair * 1.2, hair * 1.2), hair, c);
        }
    }
}

// Buttons -------------------------------------------------------------------

/// 28pt, or 24pt in toolbars and banners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSize {
    Regular,
    Toolbar,
}

impl ButtonSize {
    fn height(self) -> f32 {
        match self {
            ButtonSize::Regular => 28.0,
            ButtonSize::Toolbar => 24.0,
        }
    }

    fn text(self) -> f32 {
        match self {
            ButtonSize::Regular => 13.0,
            ButtonSize::Toolbar => 12.0,
        }
    }
}

pub(in crate::ui) fn button_width(ui: &mut Ui, b: &ButtonView, size: ButtonSize) -> f32 {
    let s = ui.s;
    let pad = if b.kind == ButtonKind::Ghost { 7.0 } else { 10.0 };
    let mut w = 2.0 * pad * s + ui.width(&b.label, Font::UiMedium, size.text() * s);
    if b.label.is_empty() {
        w -= 8.0 * s;
    }
    if b.icon.is_some() {
        w += 22.0 * s;
    }
    if let Some(k) = &b.keys {
        w += 8.0 * s + keycap_width(ui, k);
    }
    w
}

/// A button: default (raised), primary (mint), danger, or ghost (no
/// border), with its icon and a trailing keycap. Left edge at `x`; its rect.
pub(in crate::ui) fn button(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, b: &ButtonView, size: ButtonSize, hover: bool) -> Rect {
    let (s, hair) = (ui.s, ui.hair);
    let h = size.height() * s;
    let w = button_width(ui, b, size);
    let r = Rect::new(x, cy - h / 2.0, w, h);
    let (fill, border, color, key) = match b.kind {
        // A disabled button: no fill, no hover, its border at half and its
        // words and keycap dim at 60%: still a button, plainly one that
        // does not work now.
        _ if b.disabled => (NONE, DISABLED_BORDER, DISABLED, DISABLED),
        ButtonKind::Default => (if hover { HOVER } else { SURFACE_2 }, BORDER, TEXT, DIM_RAISED),
        ButtonKind::Primary => (SELECTED, SELECTED_BORDER, MINT, DIM_RAISED),
        ButtonKind::Danger => (DANGER_FILL, DANGER_BORDER, DANGER, DIM_RAISED),
        // Every button that works has a 1 pt border and the text colour;
        // a ghost one has no fill until hovered.
        ButtonKind::Ghost => (if hover { HOVER } else { NONE }, BORDER, TEXT, DIM_RAISED),
    };
    framed(out, r, 7.0 * s, fill, border, if border[3] > 0.0 { hair } else { 0.0 });
    let pad = if b.kind == ButtonKind::Ghost { 7.0 } else { 10.0 };
    let mut at = x + pad * s;
    if let Some(i) = b.icon {
        icon(out, i, at, cy - 7.0 * s, 14.0 * s, color);
        at += 22.0 * s;
    }
    if !b.label.is_empty() {
        let tsize = size.text() * s;
        text(out, at, cy, b.label.clone(), (Font::UiMedium, tsize, color), None);
        at += ui.width(&b.label, Font::UiMedium, tsize) + 8.0 * s;
    }
    if let Some(k) = &b.keys {
        keycap(ui, out, at, cy, k, key);
    }
    r
}

// Text input ----------------------------------------------------------------

/// A one-line field in `r` (30–32pt): the window's colour, a search icon,
/// the text or its placeholder, the caret, selection and composition, and
/// a keycap on the right (`/`, `⌘K`). A focused field has a mint border
/// and gives the input method its caret.
pub(in crate::ui) fn input(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &InputView, keys: Option<&str>) {
    let (s, hair) = (ui.s, ui.hair);
    let border = if v.focused { SELECTED_BORDER } else { BORDER };
    framed(out, r, 8.0 * s, WINDOW, border, hair);
    let cy = r.y + r.h / 2.0;
    icon(out, Icon::Search, r.x + 10.0 * s, cy - 7.0 * s, 14.0 * s, DIM);
    let x0 = r.x + 32.0 * s;
    let mut right = r.x + r.w - 6.0 * s;
    if let Some(k) = keys {
        let kw = keycap_width(ui, k);
        if right - kw > x0 + 40.0 * s {
            keycap(ui, out, right - kw, cy, k, DIM);
            right -= kw + 8.0 * s;
        }
    }
    let room = (right - x0).max(0.0);
    let size = 13.0 * s;
    if v.text.is_empty() {
        if !v.focused || v.preedit.is_none() {
            // Past the caret's room: the caret never sits on its first letter.
            let inset = super::cards::CARET_ROOM * s;
            text_cut(ui, out, x0 + inset, cy, &v.placeholder, (Font::Ui, size, DIM), room - inset);
        }
        if v.focused {
            caret(ui, out, x0, cy);
        }
        return;
    }
    let caret_at = v.caret.min(v.text.len());
    // Whole characters go from the front until the caret fits.
    let mut start = 0;
    while start < caret_at && ui.width(&v.text[start..caret_at], Font::Ui, size) > room - 2.0 * s {
        start = crate::tabs::next_boundary(&v.text, start).unwrap_or(caret_at).min(caret_at);
    }
    let x_of = |ui: &mut Ui, at: usize| x0 + ui.width(&v.text[start..at.clamp(start, v.text.len())], Font::Ui, size).min(room);
    if let Some((a, b)) = v.selection.filter(|&(a, b)| a < b && b <= v.text.len()).filter(|_| v.focused) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(out, Rect::new(xa, cy - 8.0 * s, (xb - xa).max(0.0), 16.0 * s), 2.0 * s, rgb(0x7FD6B0, 0.32));
    }
    if let Some((a, b)) = v.preedit.filter(|&(a, b)| a <= b && b <= v.text.len()) {
        let (xa, xb) = (x_of(ui, a), x_of(ui, b));
        quad(out, Rect::new(xa, cy + 7.0 * s, (xb - xa).max(0.0), 1.0 * s), 0.0, TEXT);
    }
    text(out, x0, cy, v.text[start..].to_string(), (Font::Ui, size, TEXT), Some(room));
    if v.focused {
        let cx = x_of(ui, caret_at);
        caret(ui, out, cx, cy);
    }
}

fn caret(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32) {
    let s = ui.s;
    let c = Rect::new(x, cy - 8.0 * s, 1.5 * s, 16.0 * s);
    quad(out, c, 0.0, MINT);
    ui.caret = Some(c);
}

// Labels, status letters, avatars, counts -------------------------------------

/// An 11pt uppercase label tracked 0.08em ("STAGED"), with its count in
/// the mono font after it; its width.
pub(in crate::ui) fn section_label(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, label: &str, count: Option<usize>) -> f32 {
    let s = ui.s;
    let size = 11.0 * s;
    let track = 0.08 * size;
    let mut at = x;
    // Labels have no letter spacing: each letter goes on its own.
    for c in label.to_uppercase().chars() {
        let t = c.to_string();
        text(out, at, cy, t.clone(), (Font::UiBold, size, DIM_RAISED), None);
        at += ui.width(&t, Font::UiBold, size) + track;
    }
    if let Some(n) = count {
        let t = n.to_string();
        at += 8.0 * s - track;
        text(out, at, cy, t.clone(), (Font::MonoBold, size, DIM_RAISED), None);
        at += ui.width(&t, Font::MonoBold, size);
    }
    at - x
}

impl Status {
    pub fn letter(self) -> &'static str {
        match self {
            Status::Modified => "M",
            Status::Added => "A",
            Status::Deleted => "D",
            Status::Renamed => "R",
            Status::Untracked => "?",
            Status::Copied => "C",
            Status::TypeChanged => "T",
            Status::Conflicted => "U",
        }
    }

    pub fn tone(self) -> Tone {
        match self {
            Status::Modified => Tone::Orange,
            Status::Added => Tone::Mint,
            Status::Deleted => Tone::Danger,
            Status::Renamed => Tone::Purple,
            Status::Untracked => Tone::Blue,
            Status::Copied => Tone::Purple,
            Status::TypeChanged => Tone::Orange,
            Status::Conflicted => Tone::Danger,
        }
    }
}

/// An 18pt box with a file's status letter, outlined in its colour.
pub(in crate::ui) fn status_box(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, st: Status) {
    let (s, hair) = (ui.s, ui.hair);
    let c = tone(st.tone());
    let side = 18.0 * s;
    framed(out, Rect::new(x, cy - side / 2.0, side, side), 5.0 * s, NONE, c, hair);
    let size = 11.0 * s;
    let w = ui.width(st.letter(), Font::MonoBold, size);
    text(out, x + (side - w) / 2.0, cy, st.letter(), (Font::MonoBold, size, c), None);
}

/// The ring colours avatars take, one per person.
pub const RINGS: [Rgba; 5] = [MINT, PURPLE, ORANGE, BLUE, AMBER];

/// A person's ring colour: the same for the same name, in any case.
pub fn ring(name: &str) -> Rgba {
    // FNV-1a: stable across runs and platforms, unlike the std hasher.
    let mut h: u32 = 0x811C_9DC5;
    for b in name.trim().to_lowercase().bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    RINGS[h as usize % RINGS.len()]
}

/// Up to two initials: of the first and last words ("Zoë Ångström" →
/// "ZÅ", "you" → "Y").
pub fn initials(name: &str) -> String {
    // Letters only: "dependabot[bot]" is "D", "@kenji-mori" is "K".
    let words: Vec<&str> = name.split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '.').filter(|w| w.chars().any(char::is_alphabetic)).collect();
    let first = |w: &str| w.chars().find(|c| c.is_alphabetic()).map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    match words.as_slice() {
        [] => String::new(),
        [one] => first(one),
        [a, .., b] => first(a) + &first(b),
    }
}

/// A 16pt avatar: initials in a ringed circle, centred on `cy`; its width.
pub(in crate::ui) fn avatar(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, name: &str) -> f32 {
    let (s, hair) = (ui.s, ui.hair);
    let d = 16.0 * s;
    let c = ring(name);
    framed(out, Rect::new(x, cy - d / 2.0, d, d), d / 2.0, SURFACE_2, c, hair);
    let t = initials(name);
    let size = 8.0 * s;
    let w = ui.width(&t, Font::UiBold, size);
    text(out, x + (d - w) / 2.0, cy, t, (Font::UiBold, size, c), None);
    d
}

/// "+N −M": what was added in mint, removed in danger; a side that is 0
/// is left out, unless both are.
pub fn counts(added: u32, removed: u32) -> Vec<(String, Rgba)> {
    let mut v = Vec::new();
    if added > 0 || removed == 0 {
        v.push((format!("+{added}"), MINT));
    }
    if removed > 0 {
        v.push((format!("−{removed}"), DANGER));
    }
    v
}

/// The counts right-aligned to `right`; their width.
pub(in crate::ui) fn draw_counts(ui: &mut Ui, out: &mut Vec<Prim>, right: f32, cy: f32, added: u32, removed: u32) -> f32 {
    let s = ui.s;
    let size = 12.0 * s;
    let parts = counts(added, removed);
    let widths: Vec<f32> = parts.iter().map(|(t, _)| ui.width(t, Font::Mono, size)).collect();
    let total = widths.iter().sum::<f32>() + 6.0 * s * parts.len().saturating_sub(1) as f32;
    let mut at = right - total;
    for ((t, c), w) in parts.into_iter().zip(widths) {
        text(out, at, cy, t, (Font::Mono, size, c), None);
        at += w + 6.0 * s;
    }
    total
}

// Rows ----------------------------------------------------------------------

/// A row's background: selected (`selection`), hovered, or nothing.
/// `on_card` when the row is on a surface-2 card.
pub(in crate::ui) fn row_fill(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, selected: bool, hover: bool, on_card: bool) {
    if selected {
        selection(ui, out, r, on_card, true);
    } else if hover {
        quad(out, r, ROW_RADIUS * ui.s, HOVER);
    }
}

/// Corners of a row's fill.
pub const ROW_RADIUS: f32 = 6.0;
/// Width of the selection's bar.
pub const SELECTION_BAR: f32 = 2.0;

/// The selection of a row, the same everywhere: surface-2 (the hover
/// colour on a surface-2 card) with a 2 pt bar down its left, mint while
/// the keys are here, grey while a field or another pane has them. Never
/// a mint fill or border, which is the primary button's.
pub(in crate::ui) fn selection(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, on_card: bool, focused: bool) {
    let s = ui.s;
    quad(out, r, ROW_RADIUS * s, if on_card { HOVER } else { SURFACE_2 });
    let inset = (ROW_RADIUS * s / 2.0).min(r.h / 4.0);
    quad(out, Rect::new(r.x, r.y + inset, SELECTION_BAR * s, (r.h - 2.0 * inset).max(0.0)), SELECTION_BAR * s / 2.0, if focused { MINT } else { DIM });
}

/// Dim text where it is drawn: raised on a hover, lighter on a selection.
fn dim_on(selected: bool, hover: bool) -> Rgba {
    if selected {
        DIM_SELECTED
    } else if hover {
        DIM_RAISED
    } else {
        DIM
    }
}

fn span_color(sp: &Span, selected: bool, hover: bool) -> Rgba {
    if sp.tone == Tone::Dim { dim_on(selected, hover) } else { tone(sp.tone) }
}

fn span_font(sp: &Span) -> Font {
    if sp.mono { Font::Mono } else { Font::Ui }
}

/// What an inline item may go past its room by, in points: rounding.
const FIT_SLACK: f32 = 0.5;

/// Inline items from `x`, up to `right`: texts, avatars, chips, counts,
/// icons with a word. Items that do not fit are left out from the end;
/// the last text is cut instead when it can be. Returns where they end.
fn inlines(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, right: f32, items: &[Inline], (selected, hover): (bool, bool)) -> f32 {
    let s = ui.s;
    let size = 12.0 * s;
    let mut at = x;
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            at += 8.0 * s;
        }
        let room = right - at;
        if room <= 8.0 * s {
            break;
        }
        match item {
            Inline::Text(sp) => {
                let font = span_font(sp);
                at += text_cut(ui, out, at, cy, &sp.text, (font, size, span_color(sp, selected, hover)), room);
            }
            // Measured as `inlines_width` measures them, with a hair to
            // spare: `room` is `right` less where the row put the items
            // (`right` less their width), which in f32 can come out a hair
            // under that width.
            Inline::Chip(c) => {
                if chip_width(ui, c) > room + FIT_SLACK * s {
                    break;
                }
                at = chip(ui, out, at, cy, c).x + chip_width(ui, c);
            }
            Inline::Counts(a, r) => {
                let parts = counts(*a, *r);
                let w = parts.iter().map(|(t, _)| ui.width(t, Font::Mono, size)).sum::<f32>() + 6.0 * s * parts.len().saturating_sub(1) as f32;
                if w > room + FIT_SLACK * s {
                    break;
                }
                at += draw_counts(ui, out, at + w, cy, *a, *r);
            }
        }
    }
    at
}

/// Width of inline items as `inlines` draws them, all of them.
fn inlines_width(ui: &mut Ui, items: &[Inline]) -> f32 {
    let s = ui.s;
    let size = 12.0 * s;
    let mut w = 8.0 * s * items.len().saturating_sub(1) as f32;
    for item in items {
        w += match item {
            Inline::Text(sp) => ui.width(&sp.text, span_font(sp), size),
            Inline::Chip(c) => chip_width(ui, c),
            Inline::Counts(a, r) => {
                let parts = counts(*a, *r);
                parts.iter().map(|(t, _)| ui.width(t, Font::Mono, size)).sum::<f32>() + 6.0 * s * parts.len().saturating_sub(1) as f32
            }
        };
    }
    w
}

/// A one-line row (28pt): a status letter or icon, the text (a path's
/// folder dim, its name bright), and right-aligned items. Under the
/// pointer its buttons show in place of the hints: their rects and actions.
pub(in crate::ui) fn one_line_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &OneLine, selected: bool, hover: bool) -> Vec<(Rect, u8)> {
    let s = ui.s;
    row_fill(ui, out, r, selected, hover, false);
    let cy = r.y + r.h / 2.0;
    let mut x = r.x + 8.0 * s;
    match row.lead {
        Lead::None => {}
        Lead::Status(st) => {
            status_box(ui, out, x, cy, st);
            x += 28.0 * s;
        }
    }
    let right = r.x + r.w - 8.0 * s;
    let rw = inlines_width(ui, &row.right).min((right - x) / 2.0);
    if !row.right.is_empty() {
        inlines(ui, out, right - rw, cy, right, &row.right, (selected, hover));
    }
    let mut end = right - rw - if row.right.is_empty() { 0.0 } else { 10.0 * s };
    let mut shown = Vec::new();
    for b in row.buttons.iter().rev().filter(|_| hover) {
        let bw = button_width(ui, &b.button, ButtonSize::Toolbar);
        if end - bw - 10.0 * s <= x + 120.0 * s {
            break;
        }
        let on = matches!(ui.hover, Hit::GitRowAction(_, a) if a == b.action);
        shown.push((button(ui, out, end - bw, cy, &b.button, ButtonSize::Toolbar, on), b.action));
        end -= bw + if shown.len() < row.buttons.len() { 6.0 } else { 10.0 } * s;
    }
    // The hints of a selected row, left of the right-hand items, while the
    // text keeps room.
    if selected && shown.is_empty() && !row.hints.is_empty() {
        let hw = hints_width(ui, &row.hints);
        if end - hw - 10.0 * s > x + 120.0 * s {
            hints(ui, out, end - hw, cy, &row.hints);
            end -= hw + 10.0 * s;
        }
    }
    let size = 12.5 * s;
    let font = |sp: &Span| if sp.mono { Font::Mono } else { Font::Ui };
    // With `keep_last` the last span is measured first and what is before
    // it gets the rest.
    let last_w = match row.text.last() {
        Some(sp) if row.keep_last && row.text.len() > 1 => ui.width(&sp.text, font(sp), size).min((end - x).max(0.0)),
        _ => 0.0,
    };
    let mut at = x;
    let n = row.text.len();
    for (i, sp) in row.text.iter().enumerate() {
        let reserve = if row.keep_last && i + 1 < n { last_w } else { 0.0 };
        let room = end - at - reserve;
        if room <= 4.0 * s {
            if reserve > 0.0 {
                continue;
            }
            break;
        }
        at += text_cut(ui, out, at, cy, &sp.text, (font(sp), size, span_color(sp, selected, hover)), room);
    }
    shown
}

/// Keycaps with a word each ("u unstage ↩ diff"), in dim-selected.
fn hints(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, hs: &[super::Hint]) {
    let s = ui.s;
    let size = 12.0 * s;
    let mut at = x;
    for (i, h) in hs.iter().enumerate() {
        if i > 0 {
            at += 6.0 * s;
        }
        at += keycaps(ui, out, at, cy, &h.keys, DIM_SELECTED) + 6.0 * s;
        text(out, at, cy, h.word.clone(), (Font::Ui, size, DIM_SELECTED), None);
        at += ui.width(&h.word, Font::Ui, size);
    }
}

fn hints_width(ui: &mut Ui, hs: &[super::Hint]) -> f32 {
    let s = ui.s;
    let mut w = 6.0 * s * hs.len().saturating_sub(1) as f32;
    for h in hs {
        w += keycaps_width(ui, &h.keys) + 6.0 * s + ui.width(&h.word, Font::Ui, 12.0 * s);
    }
    w
}

/// A label row inside a list: the section label and its count, and the button
/// for all of it at the right.
pub(in crate::ui) fn label_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, label: &str, count: Option<usize>, all: Option<&super::ActionView>) {
    let s = ui.s;
    let end = r.x + 8.0 * s + section_label(ui, out, r.x + 8.0 * s, r.y + r.h - 11.0 * s, label, count);
    if let Some(a) = all {
        let (w, hit) = (button_width(ui, &a.button, ButtonSize::Toolbar), Hit::GitAction(a.action));
        let x = r.x + r.w - 8.0 * s - w;
        if x > end + 10.0 * s {
            let hover = ui.hover == hit;
            let b = button(ui, out, x, r.y + r.h - 12.0 * s, &a.button, ButtonSize::Toolbar, hover);
            ui.hits.push((b, hit));
        }
    }
}

// Surfaces ------------------------------------------------------------------

/// The part `part` of a card (surface `fill`, 1pt border, corners of
/// `radius`) in `r`: the top part has the top corners and border, the
/// bottom part the bottom ones, a middle part only the sides. Each part
/// stays inside `r`.
pub(in crate::ui) fn card_part(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, part: super::CardPart, radius: f32, fill: Rgba) {
    card_part_lined(ui, out, r, part, (radius, fill, BORDER));
}

/// The border of a box under the pointer.
pub const BORDER_HOVER: Rgba = rgb(0x4A5063, 1.0);

/// `card_part` with its border in `border`.
pub(in crate::ui) fn card_part_lined(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, part: super::CardPart, (radius, fill, border): (f32, Rgba, Rgba)) {
    let hair = ui.hair;
    if part == super::CardPart::Whole {
        framed(out, r, radius, fill, border, hair);
        return;
    }
    let rad = radius.min(r.h / 2.0).min(r.w / 2.0);
    let inner = Rect::new(r.x + hair, r.y, (r.w - 2.0 * hair).max(0.0), r.h);
    match part {
        super::CardPart::Top => {
            quad(out, r, rad, border);
            quad(out, Rect::new(r.x, r.y + rad, r.w, (r.h - rad).max(0.0)), 0.0, border);
            let i = Rect::new(inner.x, r.y + hair, inner.w, (r.h - hair).max(0.0));
            quad(out, i, (rad - hair).max(0.0), fill);
            quad(out, Rect::new(i.x, r.y + rad, i.w, (r.h - rad).max(0.0)), 0.0, fill);
        }
        super::CardPart::Bottom => {
            quad(out, r, rad, border);
            quad(out, Rect::new(r.x, r.y, r.w, (r.h - rad).max(0.0)), 0.0, border);
            let i = Rect::new(inner.x, r.y, inner.w, (r.h - hair).max(0.0));
            quad(out, i, (rad - hair).max(0.0), fill);
            quad(out, Rect::new(i.x, r.y, i.w, (r.h - rad).max(0.0)), 0.0, fill);
        }
        _ => {
            quad(out, r, 0.0, border);
            quad(out, inner, 0.0, fill);
        }
    }
}

/// A card: surface-2, a 1pt border, 12pt corners.
pub(in crate::ui) fn card(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect) {
    framed(out, r, 12.0 * ui.s, SURFACE_2, BORDER, ui.hair);
}

/// The design's hard shadow under `r`: three stacked rectangles, no blur
/// (`0 3 0 1 / .42, 0 8 0 2 / .24, 0 14 0 3 / .12`). The first is on top,
/// so they are drawn last to first.
pub fn hard_shadow(out: &mut Vec<Prim>, r: Rect, radius: f32, s: f32) {
    for (dy, spread, alpha) in [(14.0, 3.0, 0.12), (8.0, 2.0, 0.24), (3.0, 1.0, 0.42)] {
        let (d, g) = (dy * s, spread * s);
        quad(out, Rect::new(r.x - g, r.y + d - g, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, [0.0, 0.0, 0.0, alpha]);
    }
}

/// The 2pt mint focus outline, 2pt outside `r`.
pub fn focus_ring(out: &mut Vec<Prim>, r: Rect, radius: f32, s: f32) {
    let g = 4.0 * s;
    framed(out, Rect::new(r.x - g, r.y - g, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, NONE, MINT, 2.0 * s);
}

/// Height of one skeleton row, with the gap under it: a loaded pull
/// request's row and its gap, so nothing jumps when the rows come.
pub const SKELETON_H: f32 = crate::ui::git::pr::ROW_H + crate::ui::git::ROW_GAP;

/// Widths of the skeleton rows' two bars, in turn: they differ so the
/// rows read as text to come, not as a table.
pub const SKELETON_WIDTHS: [(f32, f32); 5] = [(0.78, 0.52), (0.64, 0.44), (0.82, 0.58), (0.56, 0.40), (0.70, 0.50)];

/// Skeleton row `k` in `r` (its width, `SKELETON_H` tall): a square and a
/// bar, then a pill and a shorter bar under them. Flat, no shimmer.
pub fn skeleton(out: &mut Vec<Prim>, r: Rect, k: usize, s: f32) {
    let (a, b) = SKELETON_WIDTHS[k % SKELETON_WIDTHS.len()];
    let (x, w) = (r.x + 12.0 * s, (r.w - 24.0 * s).max(0.0));
    let y = r.y + 10.0 * s;
    quad(out, Rect::new(x, y, 14.0 * s, 14.0 * s), 4.0 * s, SURFACE_2);
    quad(out, Rect::new(x + 22.0 * s, y + 2.0 * s, ((w - 22.0 * s) * a).max(0.0), 10.0 * s), 4.0 * s, SURFACE_2);
    let y2 = y + 21.0 * s;
    quad(out, Rect::new(x + 22.0 * s, y2, 14.0 * s, 10.0 * s), 5.0 * s, SURFACE_2);
    quad(out, Rect::new(x + 44.0 * s, y2 + 1.0 * s, ((w - 44.0 * s) * b).max(0.0), 8.0 * s), 4.0 * s, HOVER);
}

// Text that wraps -----------------------------------------------------------

/// Lines of runs laid out by `flow`, each with its width.
pub type Lines = Vec<(Vec<Run>, f32)>;

/// One run of a laid-out line: its text, font and colour, and where it
/// starts from the line's left.
pub struct Run {
    pub text: String,
    pub font: Font,
    pub color: Rgba,
    pub x: f32,
}

/// `spans` in lines at most `max` wide, the plain ones in `font`, mono
/// ones in the mono font; words longer than a line are cut. Each line's
/// runs and width.
pub(in crate::ui) fn flow(ui: &mut Ui, spans: &[Span], font: Font, size: f32, max: f32) -> Lines {
    let mut lines: Lines = vec![(Vec::new(), 0.0)];
    let space = |ui: &mut Ui, f: Font| ui.width(" ", f, size);
    for sp in spans {
        let f = if sp.mono { Font::Mono } else { font };
        let color = tone(sp.tone);
        // Words with the spaces before them kept, so "a " + "b" stays "a b".
        let mut first = true;
        for word in sp.text.split(' ') {
            let lead_space = !first;
            first = false;
            if word.is_empty() {
                if lead_space {
                    let line = lines.last_mut().unwrap();
                    line.1 += space(ui, f);
                }
                continue;
            }
            let ww = ui.width(word, f, size);
            let gap = if lead_space { space(ui, f) } else { 0.0 };
            let at = lines.last().unwrap().1;
            if at + gap + ww > max && at > 0.0 {
                lines.push((Vec::new(), 0.0));
            }
            let line = lines.last_mut().unwrap();
            let x = if line.1 > 0.0 { line.1 + gap } else { 0.0 };
            let shown = if ww > max { ellipsize(ui, word, f, size, max) } else { word.to_string() };
            let w = ui.width(&shown, f, size).min(max);
            let line = lines.last_mut().unwrap();
            line.0.push(Run { text: shown, font: f, color, x });
            line.1 = x + w;
        }
    }
    lines.retain(|(runs, _)| !runs.is_empty());
    lines
}

/// `flow`, with no word left alone on the last line when narrowing the
/// lines (a few tries, never to more lines) brings one down to it.
pub(in crate::ui) fn flow_balanced(ui: &mut Ui, spans: &[Span], font: Font, size: f32, max: f32) -> Lines {
    let lines = flow(ui, spans, font, size, max);
    let orphan = |l: &Lines| l.len() > 1 && l.last().is_some_and(|(runs, _)| runs.len() == 1);
    if !orphan(&lines) {
        return lines;
    }
    for k in 1..=6 {
        let narrower = flow(ui, spans, font, size, max * (1.0 - 0.06 * k as f32));
        if narrower.len() > lines.len() {
            break;
        }
        if !orphan(&narrower) {
            return narrower;
        }
    }
    lines
}

/// Draw lines from `flow`, each starting at `x` (or centred on `x` when
/// `centre`), the first centred on `cy`, `lh` apart; the height taken.
pub fn draw_flow(out: &mut Vec<Prim>, lines: Lines, x: f32, cy: f32, size: f32, lh: f32, centre: bool) -> f32 {
    let n = lines.len();
    for (k, (runs, w)) in lines.into_iter().enumerate() {
        let x0 = if centre { x - w / 2.0 } else { x };
        for run in runs {
            text(out, x0 + run.x, cy + k as f32 * lh, run.text, (run.font, size, run.color), None);
        }
    }
    n as f32 * lh
}

// States --------------------------------------------------------------------

/// The empty and error states in `area`: an icon in a tile, a title, the
/// text in lines, the buttons (hits `GitAction(i)`), and a note at the
/// bottom. Centred both ways.
pub(in crate::ui) fn notice(ui: &mut Ui, out: &mut Vec<Prim>, area: Rect, n: &NoticeView, hover: crate::ui::Hit) {
    let (s, hair) = (ui.s, ui.hair);
    let max = (area.w - 52.0 * s).max(40.0 * s);
    let size = 12.5 * s;
    let lines = flow(ui, &n.text, Font::Ui, size, max);
    let text_h = lines.len() as f32 * 18.0 * s;
    let buttons = !n.actions.is_empty();
    let h = 40.0 * s + 10.0 * s + 18.0 * s + if text_h > 0.0 { 10.0 * s + text_h } else { 0.0 } + if buttons { 14.0 * s + 28.0 * s } else { 0.0 };
    let note_h = if n.note.is_empty() { 0.0 } else { 30.0 * s };
    let mut y = area.y + ((area.h - note_h - h) / 2.0).max(0.0);
    let cx = area.x + area.w / 2.0;
    let tile = Rect::new(cx - 20.0 * s, y, 40.0 * s, 40.0 * s);
    framed(out, tile, 12.0 * s, SURFACE_2, BORDER, hair);
    icon(out, n.icon, cx - 9.0 * s, tile.y + 11.0 * s, 18.0 * s, tone(n.tone));
    y += 50.0 * s;
    let tsize = 14.0 * s;
    let title = ellipsize(ui, &n.title, Font::UiBold, tsize, area.w - 16.0 * s);
    let tw = ui.width(&title, Font::UiBold, tsize);
    text(out, cx - tw / 2.0, y + 9.0 * s, title, (Font::UiBold, tsize, TEXT), None);
    y += 18.0 * s;
    if text_h > 0.0 {
        y += 10.0 * s;
        let lines = lines.into_iter().map(|(runs, w)| (runs.into_iter().map(|r| Run { color: if r.color == TEXT { TEXT_2 } else { r.color }, ..r }).collect(), w)).collect();
        draw_flow(out, lines, cx, y + 9.0 * s, size, 18.0 * s, true);
        y += text_h;
    }
    if buttons {
        y += 14.0 * s;
        let widths: Vec<f32> = n.actions.iter().map(|b| button_width(ui, b, ButtonSize::Regular)).collect();
        let total = widths.iter().sum::<f32>() + 8.0 * s * (widths.len() - 1) as f32;
        let mut x = cx - total / 2.0;
        for (i, b) in n.actions.iter().enumerate() {
            let hit = Hit::GitAction(i as u8);
            let r = button(ui, out, x, y + 14.0 * s, b, ButtonSize::Regular, hover == hit);
            ui.hits.push((r, hit));
            x += widths[i] + 8.0 * s;
        }
    }
    if !n.note.is_empty() {
        let lines = flow(ui, &n.note, Font::Ui, 12.0 * s, area.w - 16.0 * s);
        let lines = lines.into_iter().map(|(runs, w)| (runs.into_iter().map(|r| Run { color: if r.font == Font::Mono { TEXT_2 } else { DIM }, ..r }).collect(), w)).collect();
        draw_flow(out, lines, cx, area.y + area.h - 14.0 * s - 8.0 * s, 12.0 * s, 17.0 * s, true);
    }
}

/// The amber banner over cached content, in `r` (`BANNER_H` tall): the
/// offline icon, what happened in bold, what is shown, and Retry. One that
/// tells of something `done` has a tick and no amber.
pub(in crate::ui) fn banner(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, b: &BannerView, done: bool, hover: crate::ui::Hit) {
    let (s, hair) = (ui.s, ui.hair);
    let (fill, border, mark, tint) = if done { (SURFACE_2, BORDER, Icon::Check, MINT) } else { (AMBER_FILL, AMBER_BORDER, Icon::Offline, AMBER) };
    framed(out, r, 9.0 * s, fill, border, hair);
    let cy = r.y + r.h / 2.0;
    icon(out, mark, r.x + 10.0 * s, cy - 7.5 * s, 15.0 * s, tint);
    let mut right = r.x + r.w - 10.0 * s;
    if let Some(a) = &b.action {
        let w = button_width(ui, a, ButtonSize::Toolbar);
        let hit = Hit::GitAction(BANNER);
        let br = button(ui, out, right - w, cy, a, ButtonSize::Toolbar, hover == hit);
        ui.hits.push((br, hit));
        right -= w + 8.0 * s;
    }
    let x = r.x + 33.0 * s;
    let size = 12.0 * s;
    let sw = text_cut(ui, out, x, cy, &b.strong, (Font::UiBold, size, TEXT), right - x);
    let tx = x + sw + ui.width(" ", Font::Ui, size);
    if right - tx > 12.0 * s {
        text_cut(ui, out, tx, cy, &b.text, (Font::Ui, size, TEXT), right - tx);
    }
}

/// A checkbox (15pt rounded square, ticked or not) centred on `cy`.
pub fn checkbox(out: &mut Vec<Prim>, x: f32, cy: f32, on: bool, s: f32) {
    let size = 15.0 * s;
    let mut p = Pen::new(out, x, cy - size / 2.0, size, if on { MINT } else { TEXT_2 });
    p.rect(4.0, 4.0, 16.0, 16.0, 4.0);
    if on {
        p.line(&[(8.0, 12.5), (11.0, 15.5), (16.0, 9.5)]);
    }
}

/// A radio button (15pt ring, a dot in it when chosen) centred on `cy`.
pub fn radio(out: &mut Vec<Prim>, x: f32, cy: f32, on: bool, s: f32) {
    let size = 15.0 * s;
    let mut p = Pen::new(out, x, cy - size / 2.0, size, if on { MINT } else { TEXT_2 });
    p.circle(12.0, 12.0, 8.0);
    if on {
        p.disc(12.0, 12.0, 3.5);
    }
}

/// Height of a dialog's field, in points.
fn field_h(f: &super::cards::FieldView) -> f32 {
    f.rows.max(1) as f32 * super::cards::FIELD_LINE + 14.0
}

/// Room the dialog takes at width `w`: its padding, title, text, box,
/// options and buttons, in pixels.
fn dialog_layout(ui: &mut Ui, d: &DialogView, w: f32) -> (Lines, Lines, f32) {
    let s = ui.s;
    let inner = w - 32.0 * s;
    let title = flow_balanced(ui, &d.title, Font::UiBold, 14.0 * s, inner - 28.0 * s);
    let body = flow_balanced(ui, &d.text, Font::Ui, 12.5 * s, inner);
    let mut h = 16.0 * s + (title.len().max(1) as f32 * 19.0 * s).max(18.0 * s);
    if !body.is_empty() {
        h += 12.0 * s + body.len() as f32 * 18.0 * s;
    }
    if d.check.is_some() {
        h += 12.0 * s + 18.0 * s;
    }
    if !d.radios.is_empty() {
        h += 12.0 * s;
        for (i, (_, sub)) in d.radios.iter().enumerate() {
            h += if i > 0 { 8.0 * s } else { 0.0 } + 18.0 * s + if sub.is_some() { 18.0 * s } else { 0.0 };
        }
    }
    if let Some(f) = &d.field {
        h += 12.0 * s + field_h(f) * s;
    }
    h += 12.0 * s + 28.0 * s + 16.0 * s;
    (title, body, h)
}

/// The confirmation over `panel`: a flat scrim, then the dialog with its
/// hard shadow, centred. Controls hit as `GitDialog(control)`; the rest
/// of the panel is `GitScrim`, which takes clicks and does nothing.
/// Returns the dialog's rect.
pub(in crate::ui) fn dialog(ui: &mut Ui, out: &mut Vec<Prim>, panel: Rect, d: &DialogView, hover: crate::ui::Hit) -> Rect {
    let (s, hair) = (ui.s, ui.hair);
    quad(out, panel, 0.0, SCRIM);
    ui.hits.push((panel, Hit::GitScrim));
    let w = (panel.w - 28.0 * s).min(440.0 * s).max(0.0);
    let (title, body, h) = dialog_layout(ui, d, w);
    let r = Rect::new(panel.x + (panel.w - w) / 2.0, panel.y + ((panel.h - h) / 2.0).max(14.0 * s), w, h);
    hard_shadow(out, r, 13.0 * s, s);
    framed(out, r, 13.0 * s, SURFACE_2, BORDER, hair);
    ui.hits.push((r, Hit::GitScrim));
    let x = r.x + 16.0 * s;
    let inner = w - 32.0 * s;
    let mut y = r.y + 16.0 * s;
    // A question for a name warns of nothing.
    let (sign, color) = if d.field.as_ref().is_some_and(|f| f.rows == 1) { (Icon::Pencil, TEXT_2) } else { (Icon::Warning, DANGER) };
    icon(out, sign, x, y, 18.0 * s, color);
    let lines = title.len().max(1) as f32;
    draw_flow(out, title, x + 28.0 * s, y + 9.5 * s, 14.0 * s, 19.0 * s, false);
    y += (lines * 19.0 * s).max(18.0 * s);
    if !body.is_empty() {
        y += 12.0 * s;
        let body = body.into_iter().map(|(runs, w)| (runs.into_iter().map(|r| Run { color: TEXT_2, ..r }).collect(), w)).collect::<Vec<_>>();
        let n = body.len() as f32;
        draw_flow(out, body, x, y + 9.0 * s, 12.5 * s, 18.0 * s, false);
        y += n * 18.0 * s;
    }
    if let Some((label, on)) = &d.check {
        y += 12.0 * s;
        let row = Rect::new(x - 4.0 * s, y - 2.0 * s, inner + 8.0 * s, 22.0 * s);
        checkbox(out, x, y + 9.0 * s, *on, s);
        text_cut(ui, out, x + 23.0 * s, y + 9.0 * s, label, (Font::Ui, 12.5 * s, TEXT_2), inner - 23.0 * s);
        ui.hits.push((row, Hit::GitDialog(Control::Check)));
        if d.focus == Control::Check {
            focus_ring(out, row, 6.0 * s, s);
        }
        y += 18.0 * s;
    }
    if !d.radios.is_empty() {
        y += 12.0 * s;
        for (i, (label, sub)) in d.radios.iter().enumerate() {
            if i > 0 {
                y += 8.0 * s;
            }
            let rh = 18.0 * s + if sub.is_some() { 18.0 * s } else { 0.0 };
            let row = Rect::new(x - 4.0 * s, y - 2.0 * s, inner + 8.0 * s, rh + 4.0 * s);
            radio(out, x, y + 9.0 * s, d.radio == i, s);
            text_cut(ui, out, x + 23.0 * s, y + 9.0 * s, label, (Font::UiMedium, 12.5 * s, TEXT), inner - 23.0 * s);
            if let Some(sub) = sub {
                text_cut(ui, out, x + 23.0 * s, y + 27.0 * s, sub, (Font::Ui, 11.5 * s, DIM_RAISED), inner - 23.0 * s);
            }
            ui.hits.push((row, Hit::GitDialog(Control::Radio(i))));
            if d.focus == Control::Radio(i) {
                focus_ring(out, row, 6.0 * s, s);
            }
            y += rh;
        }
    }
    if let Some(f) = &d.field {
        y += 12.0 * s;
        let fr = Rect::new(x, y, inner, field_h(f) * s);
        super::cards::field_box(ui, out, fr, f, Hit::GitDialog(Control::Field));
        y += fr.h;
    }
    y += 12.0 * s;
    let cy = y + 14.0 * s;
    let right = r.x + r.w - 16.0 * s;
    let cw = button_width(ui, &d.confirm, ButtonSize::Regular);
    let confirm = button(ui, out, right - cw, cy, &d.confirm, ButtonSize::Regular, hover == Hit::GitDialog(Control::Confirm));
    let kw = button_width(ui, &d.cancel, ButtonSize::Regular);
    let cancel_x = right - cw - 8.0 * s - kw;
    let cancel = {
        // Cancel sits on the panel's colour, under the dialog's.
        let b = &d.cancel;
        let r = Rect::new(cancel_x, cy - 14.0 * s, kw, 28.0 * s);
        let fill = if hover == Hit::GitDialog(Control::Cancel) { HOVER } else { SURFACE_1 };
        framed(out, r, 7.0 * s, fill, BORDER, hair);
        text(out, r.x + 10.0 * s, cy, b.label.clone(), (Font::UiMedium, 13.0 * s, TEXT), None);
        if let Some(k) = &b.keys {
            let lw = ui.width(&b.label, Font::UiMedium, 13.0 * s);
            keycap(ui, out, r.x + 18.0 * s + lw, cy, k, DIM_RAISED);
        }
        r
    };
    ui.hits.push((cancel, Hit::GitDialog(Control::Cancel)));
    ui.hits.push((confirm, Hit::GitDialog(Control::Confirm)));
    match d.focus {
        Control::Cancel => focus_ring(out, cancel, 7.0 * s, s),
        Control::Confirm => focus_ring(out, confirm, 7.0 * s, s),
        _ => {}
    }
    r
}

// Icons ---------------------------------------------------------------------

/// The design's stroke icon `i`, `size` pixels square, top-left at (`x`,
/// `y`): its SVG drawn on the same 24 unit grid with quads. Straight
/// strokes are one quad, slanted ones small round dots along them,
/// circles and rounded rects bordered quads.
pub fn icon(out: &mut Vec<Prim>, i: Icon, x: f32, y: f32, size: f32, c: Rgba) {
    let mut p = Pen::new(out, x, y, size, c);
    match i {
        Icon::Branch => {
            p.circle(6.0, 5.0, 2.2);
            p.circle(6.0, 19.0, 2.2);
            p.circle(18.0, 7.0, 2.2);
            p.line(&[(6.0, 7.2), (6.0, 16.8)]);
            p.line(&[(18.0, 9.2), (18.0, 11.0), (6.0, 16.0)]);
        }
        Icon::PullRequest => {
            p.circle(6.0, 6.0, 2.2);
            p.circle(6.0, 18.0, 2.2);
            p.circle(18.0, 18.0, 2.2);
            p.line(&[(6.0, 8.2), (6.0, 15.8)]);
            p.line(&[(18.0, 15.8), (18.0, 8.0), (11.0, 8.0)]);
            p.line(&[(13.0, 5.5), (10.5, 8.0), (13.0, 10.5)]);
        }
        Icon::Draft => {
            p.circle(6.0, 6.0, 2.2);
            p.circle(6.0, 18.0, 2.2);
            p.circle(18.0, 18.0, 2.2);
            p.line(&[(6.0, 8.2), (6.0, 15.8)]);
            p.line(&[(18.0, 6.0), (18.0, 8.0)]);
            p.line(&[(18.0, 11.0), (18.0, 13.0)]);
        }
        Icon::Merge => {
            p.circle(6.0, 5.0, 2.2);
            p.circle(6.0, 19.0, 2.2);
            p.circle(18.0, 12.0, 2.2);
            p.line(&[(6.0, 7.2), (6.0, 16.8)]);
            p.line(&[(7.8, 6.4), (16.2, 10.8)]);
        }
        Icon::Commit => {
            p.circle(12.0, 12.0, 3.2);
            p.line(&[(3.0, 12.0), (8.8, 12.0)]);
            p.line(&[(15.2, 12.0), (21.0, 12.0)]);
        }
        Icon::Check => p.line(&[(5.0, 12.5), (9.5, 17.0), (19.0, 7.5)]),
        Icon::Cross => {
            p.line(&[(6.5, 6.5), (17.5, 17.5)]);
            p.line(&[(17.5, 6.5), (6.5, 17.5)]);
        }
        Icon::Clock => {
            p.circle(12.0, 12.0, 8.5);
            p.line(&[(12.0, 7.5), (12.0, 12.0), (15.0, 14.0)]);
        }
        Icon::Comment => p.line(&[(4.0, 5.0), (20.0, 5.0), (20.0, 16.0), (10.0, 16.0), (6.0, 20.0), (6.0, 16.0), (4.0, 16.0), (4.0, 5.0)]),
        Icon::ChevronRight => p.line(&[(9.0, 6.0), (15.0, 12.0), (9.0, 18.0)]),
        Icon::ChevronDown => p.line(&[(6.0, 9.0), (12.0, 15.0), (18.0, 9.0)]),
        Icon::Expand => {
            p.line(&[(4.0, 9.0), (4.0, 4.0), (9.0, 4.0)]);
            p.line(&[(20.0, 15.0), (20.0, 20.0), (15.0, 20.0)]);
            p.line(&[(4.0, 4.0), (10.0, 10.0)]);
            p.line(&[(20.0, 20.0), (14.0, 14.0)]);
        }
        Icon::Grid => {
            for (gx, gy) in [(4.0, 4.0), (13.0, 4.0), (4.0, 13.0), (13.0, 13.0)] {
                p.rect(gx, gy, 7.0, 7.0, 1.5);
            }
        }
        Icon::Search => {
            p.circle(10.5, 10.5, 6.0);
            p.line(&[(15.0, 15.0), (20.0, 20.0)]);
        }
        Icon::Repo => {
            p.rect(5.0, 3.0, 14.0, 18.0, 2.0);
            p.line(&[(9.0, 3.0), (9.0, 21.0)]);
            p.line(&[(12.0, 7.0), (16.0, 7.0)]);
            p.line(&[(12.0, 11.0), (16.0, 11.0)]);
        }
        Icon::ArrowUp => {
            p.line(&[(12.0, 19.0), (12.0, 5.0)]);
            p.line(&[(6.0, 11.0), (12.0, 5.0), (18.0, 11.0)]);
        }
        Icon::ArrowDown => {
            p.line(&[(12.0, 5.0), (12.0, 19.0)]);
            p.line(&[(6.0, 13.0), (12.0, 19.0), (18.0, 13.0)]);
        }
        Icon::Fetch => {
            p.line(&[(4.0, 9.0), (17.0, 9.0), (14.0, 6.0)]);
            p.line(&[(20.0, 15.0), (7.0, 15.0), (10.0, 18.0)]);
        }
        Icon::Offline => {
            p.line(&[(4.0, 9.0), (20.0, 9.0)]);
            p.line(&[(7.0, 13.0), (17.0, 13.0)]);
            p.line(&[(10.0, 17.0), (14.0, 17.0)]);
            p.line(&[(4.0, 4.0), (20.0, 20.0)]);
        }
        Icon::Lock => {
            p.rect(5.0, 11.0, 14.0, 9.0, 2.0);
            p.line(&[(8.0, 11.0), (8.0, 7.0), (16.0, 7.0), (16.0, 11.0)]);
        }
        Icon::Warning => {
            p.line(&[(12.0, 4.0), (21.0, 20.0), (3.0, 20.0), (12.0, 4.0)]);
            p.line(&[(12.0, 10.0), (12.0, 14.0)]);
            p.disc(12.0, 17.0, 1.2);
        }
        Icon::Push => {
            p.line(&[(12.0, 16.0), (12.0, 4.0)]);
            p.line(&[(7.0, 9.0), (12.0, 4.0), (17.0, 9.0)]);
            p.line(&[(5.0, 20.0), (19.0, 20.0)]);
        }
        Icon::Pull => {
            p.line(&[(12.0, 4.0), (12.0, 16.0)]);
            p.line(&[(7.0, 11.0), (12.0, 16.0), (17.0, 11.0)]);
            p.line(&[(5.0, 20.0), (19.0, 20.0)]);
        }
        Icon::Pencil => p.line(&[(4.0, 20.0), (8.0, 20.0), (19.0, 9.0), (15.0, 5.0), (4.0, 16.0), (4.0, 20.0)]),
        Icon::Plus => {
            p.line(&[(12.0, 5.0), (12.0, 19.0)]);
            p.line(&[(5.0, 12.0), (19.0, 12.0)]);
        }
    }
}

/// Draws on the icons' 24 unit grid.
struct Pen<'a> {
    out: &'a mut Vec<Prim>,
    x: f32,
    y: f32,
    /// Pixels per grid unit.
    u: f32,
    c: Rgba,
}

impl<'a> Pen<'a> {
    fn new(out: &'a mut Vec<Prim>, x: f32, y: f32, size: f32, c: Rgba) -> Self {
        Pen { out, x, y, u: size / 24.0, c }
    }

    fn at(&self, (gx, gy): (f32, f32)) -> (f32, f32) {
        (self.x + gx * self.u, self.y + gy * self.u)
    }

    /// The stroke: 2 units, as the design's `stroke-width="2"`.
    fn width(&self) -> f32 {
        2.0 * self.u
    }

    fn rect(&mut self, gx: f32, gy: f32, gw: f32, gh: f32, gr: f32) {
        let w = self.width();
        let (x, y) = self.at((gx, gy));
        let r = Rect::new(x - w / 2.0, y - w / 2.0, gw * self.u + w, gh * self.u + w);
        framed(self.out, r, gr * self.u + w / 2.0, NONE, self.c, w);
    }

    fn circle(&mut self, cx: f32, cy: f32, r: f32) {
        self.rect(cx - r, cy - r, 2.0 * r, 2.0 * r, r);
    }

    fn disc(&mut self, cx: f32, cy: f32, r: f32) {
        let (x, y) = self.at((cx - r, cy - r));
        let d = 2.0 * r * self.u;
        quad(self.out, Rect::new(x, y, d, d), d / 2.0, self.c);
    }

    /// Strokes through `points`, with round ends and joins.
    fn line(&mut self, points: &[(f32, f32)]) {
        let w = self.width();
        for pair in points.windows(2) {
            let (a, b) = (self.at(pair[0]), self.at(pair[1]));
            if (a.0 - b.0).abs() < 0.01 || (a.1 - b.1).abs() < 0.01 {
                let r = Rect::new(a.0.min(b.0) - w / 2.0, a.1.min(b.1) - w / 2.0, (a.0 - b.0).abs() + w, (a.1 - b.1).abs() + w);
                quad(self.out, r, w / 2.0, self.c);
                continue;
            }
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            let steps = (len / (w * 0.35)).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                let (px, py) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                quad(self.out, Rect::new(px - w / 2.0, py - w / 2.0, w, w), w / 2.0, self.c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Measure;

    use crate::scene::FakeMeasure as Fake;

    fn ui(m: &mut Fake, s: f32) -> Ui<'_> {
        Ui { s, hair: s.round().max(1.0), hover: Hit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None }
    }

    /// A row partly in a band shows its part: quads cut to it, text kept
    /// whole or not at all, hits only where they are in it.
    #[test]
    fn clip_band_keeps_the_part_in_the_band() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = vec![Prim::Quad(crate::scene::Quad::fill(Rect::new(0.0, 0.0, 10.0, 10.0), 0.0, TEXT))];
        let from = mark(&u, &out);
        quad(&mut out, Rect::new(0.0, 80.0, 100.0, 40.0), 12.0, SURFACE_1);
        text(&mut out, 4.0, 90.0, "cut off", (Font::Ui, 12.0, TEXT), None);
        text(&mut out, 4.0, 110.0, "shown", (Font::Ui, 12.0, TEXT), None);
        u.hits.push((Rect::new(0.0, 80.0, 100.0, 40.0), Hit::GitRow(3)));
        clip_band(&mut u, &mut out, from, 100.0, 200.0);
        assert!(matches!(&out[0], Prim::Quad(q) if q.rect.y == 0.0), "what came before is left");
        let Prim::Quad(q) = &out[1] else { panic!("{:?}", out[1]) };
        assert_eq!((q.rect.y, q.rect.h, q.radius), (100.0, 20.0, 10.0));
        let labels: Vec<&str> = out.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.as_str()) } else { None }).collect();
        assert_eq!(labels, ["shown"]);
        assert_eq!(u.hits, [(Rect::new(0.0, 100.0, 100.0, 20.0), Hit::GitRow(3))]);
    }

    /// At a scroll edge a small shape goes with its text: a button cut by
    /// the edge, a link's underline under a line left out; the row's fill
    /// is cut.
    #[test]
    fn clip_band_leaves_no_stray_shapes() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let from = mark(&u, &out);
        quad(&mut out, Rect::new(0.0, 90.0, 300.0, 30.0), 6.0, SURFACE_1);
        // A button cut by the band's top, and its hit.
        framed(&mut out, Rect::new(200.0, 92.0, 60.0, 24.0), 7.0, SURFACE_2, BORDER, 1.0);
        u.hits.push((Rect::new(200.0, 92.0, 60.0, 24.0), Hit::GitAction(3)));
        // A link's text left out, its underline inside the band.
        text(&mut out, 10.0, 100.0, "link", (Font::Ui, 12.0, BLUE), None);
        quad(&mut out, Rect::new(10.0, 106.0, 30.0, 1.0), 0.0, BLUE);
        clip_band(&mut u, &mut out, from, 101.0, 200.0);
        assert_eq!(out.len(), 1, "only the row's fill: {out:?}");
        assert!(matches!(&out[0], Prim::Quad(q) if q.rect.y == 101.0 && q.rect.w == 300.0));
        assert!(u.hits.is_empty(), "the cut button takes no click");
    }

    fn bounds(out: &[Prim], m: &mut Fake) -> Rect {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in out {
            let (a, b, c, d) = match p {
                Prim::Quad(q) => (q.rect.x, q.rect.y, q.rect.x + q.rect.w, q.rect.y + q.rect.h),
                Prim::Label(l) => {
                    let w = m.text_width(&l.text, l.font, l.size).min(l.max_width.unwrap_or(f32::MAX));
                    (l.x, l.y, l.x + w, l.y)
                }
            };
            (x0, y0, x1, y1) = (x0.min(a), y0.min(b), x1.max(c), y1.max(d));
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    #[test]
    fn initials_and_rings_are_stable() {
        assert_eq!(initials("Zoë Ångström"), "ZÅ");
        assert_eq!(initials("you"), "Y");
        assert_eq!(initials("Priya  Natarajan "), "PN");
        assert_eq!(initials("Jean Paul Sartre"), "JS");
        assert_eq!(initials("  "), "");
        assert_eq!(initials("dependabot[bot]"), "D", "letters only");
        assert_eq!(initials("@kenji-mori 2"), "KM");
        for name in ["you", "Zoë Ångström", "Kenji Mori", "Priya Natarajan"] {
            assert_eq!(ring(name), ring(name));
            assert_eq!(ring(name), ring(&name.to_uppercase()), "case does not change it");
            assert!(RINGS.contains(&ring(name)));
        }
        // Four people do not all share one colour.
        let rings: std::collections::HashSet<_> = ["you", "Zoë Ångström", "Kenji Mori", "Priya Natarajan"].iter().map(|n| format!("{:?}", ring(n))).collect();
        assert!(rings.len() > 1);
    }

    #[test]
    fn a_rows_counts_are_drawn_wherever_the_row_is() {
        // The counts are placed at `right` less their width; in f32 the room
        // left from there can come out a hair under it, and one count alone
        // was measured 6 points wider than it is: either dropped them.
        let mut m = Fake;
        for (a, r, want) in [(201, 1, vec!["+201", "−1"]), (1, 1, vec!["+1", "−1"]), (38, 0, vec!["+38"]), (0, 4, vec!["−4"])] {
            for k in 0..400 {
                let x = 3.0 + k as f32 * 0.37;
                let row = OneLine {
                    lead: Lead::None,
                    text: vec![Span::mono("src/"), Span::mono("store.rs")],
                    right: vec![Inline::Counts(a, r)],
                    hints: Vec::new(),
                    keep_last: true,
                    buttons: Vec::new(),
                };
                for s in [1.0, 2.0] {
                    let mut u = ui(&mut m, s);
                    let mut out = Vec::new();
                    one_line_row(&mut u, &mut out, Rect::new(x * s, 10.0, 317.3 * s, 28.0 * s), &row, false, false);
                    let drawn: Vec<&str> = out.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.as_str()) } else { None }).filter(|t| want.contains(t)).collect();
                    assert_eq!(drawn, want, "+{a} −{r} at x {x} scale {s}");
                }
            }
        }
    }

    #[test]
    fn counts_leave_out_zero() {
        let t = |a, r| counts(a, r).into_iter().map(|(t, _)| t).collect::<Vec<_>>();
        assert_eq!(t(38, 6), ["+38", "−6"]);
        assert_eq!(t(112, 0), ["+112"]);
        assert_eq!(t(0, 4), ["−4"]);
        assert_eq!(t(0, 0), ["+0"]);
        assert_eq!(counts(1, 1)[1].1, DANGER);
    }

    #[test]
    fn keycaps_fit_their_keys() {
        let mut m = Fake;
        let mut u = ui(&mut m, 2.0);
        let mut out = Vec::new();
        assert_eq!(keycap_width(&mut u, "j"), 40.0, "never narrower than tall");
        let w = keycap(&mut u, &mut out, 10.0, 50.0, "⇧⌘G", DIM);
        // Three characters of 13.2 and 5 points each side.
        assert!((w - (3.0 * 13.2 + 20.0)).abs() < 0.01, "{w}");
        let r = bounds(&out, &mut Fake);
        assert!((r.x, r.y, r.h) == (10.0, 30.0, 40.0) && (r.w - w).abs() < 0.01, "{r:?}");
        let mut out = Vec::new();
        let keys = vec!["g".to_string(), "o".to_string()];
        assert_eq!(keycaps(&mut u, &mut out, 0.0, 50.0, &keys, DIM), keycaps_width(&mut u, &keys));
        assert_eq!(keycaps_width(&mut u, &keys), 86.0);
    }

    #[test]
    fn buttons_and_chips_are_as_wide_as_said() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        for kind in [ButtonKind::Default, ButtonKind::Primary, ButtonKind::Danger, ButtonKind::Ghost] {
            for (icon, keys) in [(None, None), (Some(Icon::Push), Some("p".to_string())), (None, Some("⌘⌫".to_string()))] {
                let b = ButtonView { label: "Delete".into(), kind, icon, keys, disabled: kind == ButtonKind::Ghost };
                for size in [ButtonSize::Regular, ButtonSize::Toolbar] {
                    let mut out = Vec::new();
                    let r = button(&mut u, &mut out, 5.0, 100.0, &b, size, false);
                    assert_eq!(r.w, button_width(&mut u, &b, size));
                    assert_eq!(r.h, if size == ButtonSize::Regular { 28.0 } else { 24.0 });
                    let drawn = bounds(&out, &mut Fake);
                    assert!(drawn.x >= r.x - 0.01 && drawn.x + drawn.w <= r.x + r.w + 0.01, "{kind:?} {size:?}: {drawn:?} in {r:?}");
                }
            }
        }
        for style in [ChipStyle::Plain, ChipStyle::Selected, ChipStyle::Dashed, ChipStyle::Word, ChipStyle::Danger] {
            let c = ChipView { text: "Draft".into(), style, icon: Some(Icon::Draft), tone: Tone::Dim, count: Some("1".into()), keys: Some("4".into()), mono: false };
            let mut out = Vec::new();
            let r = chip(&mut u, &mut out, 0.0, 50.0, &c);
            assert_eq!(r.w, chip_width(&mut u, &c));
            let drawn = bounds(&out, &mut Fake);
            assert!(drawn.x >= -0.01 && drawn.x + drawn.w <= r.w + 0.6, "{style:?}: {drawn:?} in {r:?}");
        }
    }

    /// The shadow's three steps lie under the rect, lower and wider each.
    #[test]
    fn the_hard_shadow_steps_down() {
        let mut out = Vec::new();
        let r = Rect::new(100.0, 100.0, 200.0, 80.0);
        hard_shadow(&mut out, r, 13.0, 1.0);
        let q: Vec<&Quad> = out.iter().filter_map(|p| if let Prim::Quad(q) = p { Some(q) } else { None }).collect();
        assert_eq!(q.len(), 3);
        assert_eq!(q.iter().map(|q| q.fill[3]).collect::<Vec<_>>(), [0.12, 0.24, 0.42], "drawn from the farthest");
        assert_eq!((q[2].rect.x, q[2].rect.y, q[2].rect.w), (99.0, 102.0, 202.0));
        assert_eq!((q[0].rect.x, q[0].rect.y + q[0].rect.h), (97.0, 100.0 + 14.0 + 80.0 + 3.0));
    }

    #[test]
    fn a_dialogs_last_line_is_no_lone_word() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let spans = [Span::plain("aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii")];
        // 6 points a character at size 10: four words a line at 120, the
        // ninth alone.
        let plain = flow(&mut u, &spans, Font::Ui, 10.0, 120.0);
        assert_eq!(plain.last().map(|l| l.0.len()), Some(1), "the test's text leaves one word");
        let even = flow_balanced(&mut u, &spans, Font::Ui, 10.0, 120.0);
        assert_eq!(even.len(), plain.len());
        assert!(even.last().is_some_and(|l| l.0.len() >= 2), "no lone word last");
    }

    #[test]
    fn flow_wraps_and_keeps_mono_runs() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        // 6 points a character at size 10.
        let spans = [Span::mono("~/notes"), Span::plain(" has no "), Span::mono(".git"), Span::plain(" folder. Open a repository.")];
        let lines = flow(&mut u, &spans, Font::Ui, 10.0, 120.0);
        assert!(lines.len() > 1);
        for (runs, w) in &lines {
            assert!(*w <= 120.0 + 0.01, "{w}");
            for r in runs {
                assert!(r.x + Fake.text_width(&r.text, r.font, 10.0) <= 120.0 + 0.01);
            }
        }
        let first = &lines[0].0;
        assert_eq!((first[0].text.as_str(), first[0].font), ("~/notes", Font::Mono));
        assert_eq!(first[1].text, "has");
        assert_eq!(first[1].x, 7.0 * 6.0 + 6.0, "one space after the path");
        let all: Vec<String> = lines.iter().flat_map(|(r, _)| r.iter().map(|r| r.text.clone())).collect();
        assert_eq!(all.join(" "), "~/notes has no .git folder. Open a repository.");
        // A word longer than a line is cut to it.
        let long = flow(&mut u, &[Span::plain(&"x".repeat(100))], Font::Ui, 10.0, 60.0);
        assert_eq!(long.len(), 1);
        assert!(long[0].1 <= 60.0 && long[0].0[0].text.ends_with('…'));
    }

    /// Skeleton rows are flat bars that stay in their row.
    #[test]
    fn skeletons_stay_in_their_row() {
        for k in 0..7 {
            let mut out = Vec::new();
            let r = Rect::new(10.0, 20.0, 300.0, SKELETON_H * 2.0);
            skeleton(&mut out, r, k, 2.0);
            let b = bounds(&out, &mut Fake);
            assert!(b.x >= r.x && b.y >= r.y && b.x + b.w <= r.x + r.w && b.y + b.h <= r.y + r.h, "{k}: {b:?}");
            assert!(out.iter().all(|p| matches!(p, Prim::Quad(q) if q.border_width == 0.0)));
        }
    }

    /// Every icon stays in its square (a stroke's half width over the
    /// edge at most, as in the SVGs).
    #[test]
    fn icons_stay_in_their_square() {
        use Icon::*;
        for i in [
            Branch, PullRequest, Draft, Merge, Commit, Check, Cross, Clock, Comment, ChevronRight, ChevronDown, Expand, Grid, Search, Repo, ArrowUp,
            ArrowDown, Fetch, Offline, Lock, Warning, Push, Pull, Pencil,
        ] {
            let mut out = Vec::new();
            icon(&mut out, i, 0.0, 0.0, 24.0, MINT);
            assert!(!out.is_empty(), "{i:?}");
            let b = bounds(&out, &mut Fake);
            assert!(b.x >= -1.01 && b.y >= -1.01 && b.x + b.w <= 25.01 && b.y + b.h <= 25.01, "{i:?}: {b:?}");
        }
    }

    #[test]
    fn the_section_label_is_tracked_uppercase() {
        let mut m = Fake;
        let mut u = ui(&mut m, 1.0);
        let mut out = Vec::new();
        let w = section_label(&mut u, &mut out, 0.0, 10.0, "Staged", Some(2));
        let letters: String = out.iter().filter_map(|p| if let Prim::Label(l) = p { Some(l.text.clone()) } else { None }).collect();
        assert_eq!(letters, "STAGED2");
        // Six letters of 6.6 and their spacing, 8 points, the count.
        assert!((w - (6.0 * 6.6 + 5.0 * 0.88 + 8.0 + 6.6)).abs() < 0.01, "{w}");
    }

    #[test]
    fn status_letters() {
        let all = [Status::Modified, Status::Added, Status::Deleted, Status::Renamed, Status::Untracked, Status::Copied, Status::TypeChanged, Status::Conflicted];
        assert_eq!(all.map(Status::letter), ["M", "A", "D", "R", "?", "C", "T", "U"]);
        assert_eq!(Status::of(nyx_git::FileStatus::Unmerged).tone(), Tone::Danger);
        assert_eq!(Status::Modified.tone(), Tone::Orange);
        assert_eq!(Status::Untracked.tone(), Tone::Blue);
    }
}
