//! NyX Pilot's strip, and what it draws over the panes. The strip has the
//! place of the status bar: no pane is under it, so it never covers what is
//! pointed at, and the panes keep their size. What delivers the draft is in
//! `controls`, what is shown of it over the panes in `panel`, what an agent
//! points at in `ghost`, the place of a finding in `found`, and how voice
//! stands in `talk`.

mod controls;
mod found;
mod ghost;
mod panel;
mod talk;

pub use controls::{Button, Goes};
pub use found::Found;
pub(super) use found::mark;
pub use ghost::{Ghost, Pointer, Told};
pub(super) use panel::over;
pub use panel::{LINE, Panel, Rows, Share};

use super::statusbar::bar_rect;
use super::titlebar::close_icon;
use super::voicebar::voice_mark;
use super::*;
use crate::pilot::{Mic, Part, Slot};

/// What Pilot shows in a window.
// It holds what is typed and picked: the app cannot print it, nor its parts.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub struct PilotView {
    /// The instruction, with what is heard so far of what is being said.
    pub draft: TabEdit,
    /// Whether that is said to it.
    pub mic: Mic,
    /// What is typed goes there.
    pub keys: bool,
    /// The targets A and B.
    pub chips: [Option<Chip>; 2],
    /// The request to repair findings.
    pub request: Option<Chip>,
    /// A third pick waits: a click on a chip says which target it replaces.
    pub asks: bool,
    /// The targets that are in view.
    pub outlines: Vec<Outline>,
    /// The pick that waits, while it is in view.
    pub waits: Option<Outline>,
    /// What a click would pick now.
    pub over: Option<Outline>,
    /// The target whose text is shown as it would be shared: the one whose
    /// chip is under the pointer.
    pub share: Option<Share>,
    /// What lies over the panes until it is closed.
    pub panel: Option<Panel>,
    /// The agent the draft goes to.
    pub goes: Goes,
    /// There is something to share.
    pub full: bool,
    /// The targets that agent points at, those of them in view.
    pub ghosts: Vec<Ghost>,
    pub pointer: Option<Pointer>,
    pub told: Told,
}

#[derive(Clone, Default, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub struct Chip {
    pub label: String,
    /// Lines of its text.
    pub lines: usize,
    /// Whether the lines around it are shared too; `None` when that cannot
    /// be chosen.
    pub around: Option<bool>,
    /// Its text is no longer in the pane.
    pub gone: bool,
}

/// Text in a pane that is pointed at, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    /// The target it is, `None` for what has no letter yet.
    pub slot: Option<Slot>,
    /// The text, a rect a row.
    pub rows: Vec<Rect>,
    /// The pane it is in.
    pub pane: Rect,
    pub on: Layer,
}

impl Outline {
    /// Lines of the diff that shows in `area`: the text of each piece, and the
    /// room of its row, which is half of it where two are side by side.
    pub fn in_panel(area: Rect, rows: &[(Rect, Rect)]) -> Option<Outline> {
        let (left, right) = rows.iter().fold((f32::MAX, f32::MIN), |(left, right), (_, row)| (left.min(row.x), right.max(row.x + row.w)));
        let pane = Rect::new(left, area.y, right - left, area.h);
        (!rows.is_empty()).then(|| Outline { slot: None, rows: rows.iter().map(|(text, _)| *text).collect(), pane, on: Layer::Git })
    }
}

/// What a thing that is pointed at is on: what is drawn there is drawn with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    Panes,
    /// The Git panel, which is drawn after the panes and may lie over them.
    Git,
    /// The page in this pane. Its view lies over all that is drawn in the
    /// window, so this goes in one over that (see `webview::pilotover`).
    Page(u64),
}

/// Height of the chips and the field in the bar.
const PIECE_H: f32 = 26.0;
/// Between the pieces of the strip.
const GAP: f32 = 8.0;
/// The field's share of the strip, and the least of it.
const FIELD: f32 = 0.42;
const FIELD_LEAST: f32 = 110.0;
/// Widest a chip's words get.
const LABEL_W: f32 = 250.0;
/// Below this a chip has no words, only its letter.
const LABEL_LEAST: f32 = 40.0;
/// A small button in a chip.
const BUTTON: f32 = 20.0;
/// A target's letter, and the least of the request's chip with its button.
const LETTER: f32 = 24.0;
const REQUEST_LEAST: f32 = 64.0;

fn color(slot: Slot) -> Rgba {
    match slot {
        Slot::A => BLUE,
        Slot::B => VIOLET,
    }
}

/// What a part of the draft is called in the strip, and in what colour.
fn sign(part: Part) -> (&'static str, Rgba) {
    match part {
        Part::Target(slot) => (slot.letter(), color(slot)),
        Part::Request => ("Fix", MINT),
    }
}

/// The chip of a part, and what takes it out.
fn chip_hits(part: Part) -> (Hit, Hit) {
    match part {
        Part::Target(slot) => (Hit::PilotChip(slot), Hit::PilotRemove(slot)),
        Part::Request => (Hit::PilotRequest, Hit::PilotDropRequest),
    }
}

fn faint(c: Rgba, alpha: f32) -> Rgba {
    [c[0], c[1], c[2], alpha]
}

/// Draws the strip. Gives the caret of its field, which the fields drawn
/// after it do not take.
pub(super) fn draw(ui: &mut Ui, st: &UiState, v: &PilotView) -> Option<Rect> {
    let s = ui.s;
    let bar = bar_rect(st, s);
    framed(&mut ui.under, bar, 10.0 * s, BAR_FILL, if v.asks { faint(ORANGE, 0.6) } else { mint(0.45) }, ui.hair);
    ui.hits.push((bar, Hit::Pilot));
    let cy = bar.y + bar.h / 2.0;
    let (mut x, mut end) = (bar.x + 14.0 * s, bar.x + bar.w - 8.0 * s);

    // From the right.
    let cancel = Rect::new(end - PIECE_H * s, cy - PIECE_H * s / 2.0, PIECE_H * s, PIECE_H * s);
    if cancel.x > x {
        button(ui, cancel, Hit::PilotCancel);
        close_icon(&mut ui.under, cancel, s, if ui.hover == Hit::PilotCancel { BRIGHT } else { BAR_MUTED });
        end = cancel.x - GAP * s;
    }
    let kept = talk::room(ui, v, end - x);
    end = controls::draw(ui, v, (x + kept, end), cy);
    end = talk::draw(ui, v, (x, end), cy, kept);

    let room = (end - x).max(0.0);
    let field_w = (FIELD * room).max(FIELD_LEAST * s).min(room);
    let left = x + room - field_w - GAP * s;
    // What the status bar must never hide, it says here.
    if st.status.voice.as_ref().is_some_and(|voice| voice.listening) {
        x += word(ui, voice_mark(true).0, (x, cy), RED, left - x);
    }
    match &st.status.says {
        Some(says) => x += word(ui, says, (x, cy), BAR_TEXT, left - x),
        None => {
            x += word(ui, if v.asks { "Replace which?" } else { "Pilot" }, (x, cy), if v.asks { ORANGE } else { BAR_MINT }, left - x);
            // With an agent, there is nothing more to point at.
            let given = matches!(v.goes, Goes::Given(..));
            let free = v.chips.iter().position(Option::is_none).filter(|_| !given);
            let most = |x: f32, rest: usize| ((left - x) / rest as f32 - GAP * s).max(0.0);
            if let Some(c) = &v.request {
                // What takes it out comes before the words of A and B, and
                // their letters before that.
                let letters = Slot::ALL.len() as f32 * (LETTER + GAP) * s;
                let least = (left - x - letters - GAP * s).min(REQUEST_LEAST * s);
                let most = most(x, Slot::ALL.len() + 1).max(least);
                x += chip(ui, Part::Request, c, (false, v.asks || given), (x, cy), most);
            }
            for slot in Slot::ALL {
                let most = most(x, Slot::ALL.len() - slot.index());
                x += match &v.chips[slot.index()] {
                    Some(c) => chip(ui, Part::Target(slot), c, (v.asks, given), (x, cy), most),
                    None if given => 0.0,
                    None => vacant(ui, slot, free == Some(slot.index()), (x, cy), most),
                };
            }
        }
    }
    if let Goes::Given(kind, to) = &v.goes {
        controls::given(ui, (x, end), cy, (*kind, to), v);
        return None;
    }
    let field = Rect::new(x, cy - PIECE_H * s / 2.0, end - x, PIECE_H * s);
    draft(ui, v, field)
}

fn button(ui: &mut Ui, r: Rect, hit: Hit) {
    if ui.hover == hit {
        quad(&mut ui.under, r, 6.0 * ui.s, BAR_RULE);
    }
    ui.hits.push((r, hit));
}

/// A word of the bar, and the room it took with the gap after it: none when
/// it has none.
fn word(ui: &mut Ui, text: &str, (x, cy): (f32, f32), ink: Rgba, most: f32) -> f32 {
    let (s, size) = (ui.s, STATUS_SIZE * ui.s);
    let text = ellipsize(ui, text, Font::UiMedium, size, most);
    let w = ui.width(&text, Font::UiMedium, size);
    if w > most {
        return 0.0;
    }
    label(&mut ui.under, x, cy, text, (Font::UiMedium, size, ink), Some(w + s));
    w + GAP * s
}

/// The field of the instruction. Without the keys it is only its text: a
/// caret says where letters go.
fn draft(ui: &mut Ui, v: &PilotView, r: Rect) -> Option<Rect> {
    let s = ui.s;
    if r.w < 24.0 * s {
        return None;
    }
    let hint = match (&v.panel, v.keys) {
        (Some(Panel::Change { .. }), _) => "Click to type here",
        (_, true) if v.mic == Mic::Listening => "Speak: only the sound goes to ElevenLabs",
        (_, true) => "Ask about it…",
        (_, false) => "⇧⌘P to type here",
    };
    let words = (Font::Ui, 13.0 * s, DIM);
    let mut caret = None;
    if v.keys {
        let count = ui.hits.len();
        let before = ui.caret.take();
        tab_field(ui, &v.draft, r, 13.0 * s);
        caret = std::mem::replace(&mut ui.caret, before);
        ui.hits.truncate(count);
    } else {
        framed(&mut ui.under, r, 6.0 * s, rgb(0x0B0F19, 0.35), BAR_RULE, ui.hair);
    }
    let (says, style) = match (v.draft.text.is_empty(), v.keys) {
        (true, _) => (hint, words),
        (false, false) => (v.draft.text.as_str(), (Font::UiMedium, 13.0 * s, BAR_TEXT)),
        (false, true) => ("", words),
    };
    if !says.is_empty() {
        let (x, most) = (r.x + 9.0 * s, r.w - 18.0 * s);
        let says = ellipsize(ui, says, style.0, style.1, most);
        label(&mut ui.under, x, r.y + r.h / 2.0, says, style, Some(most));
    }
    ui.hits.push((r, Hit::PilotField));
    caret
}

/// A slot that is free; the `next` one to be taken says how.
fn vacant(ui: &mut Ui, slot: Slot, next: bool, (x, cy): (f32, f32), most: f32) -> f32 {
    let (s, size) = (ui.s, 12.0 * ui.s);
    let least = 26.0 * s;
    if most < least {
        return 0.0;
    }
    let says = if next { "Click some text" } else { "+" };
    let words = ui.width(says, Font::Ui, size);
    let room = least + words + 8.0 * s;
    let w = if room <= most { room } else { least };
    let r = Rect::new(x, cy - PIECE_H * s / 2.0, w, PIECE_H * s);
    framed(&mut ui.under, r, 7.0 * s, NONE, BAR_RULE, ui.hair);
    label(&mut ui.under, x + 8.0 * s, cy, slot.letter(), (Font::UiBold, size, faint(color(slot), 0.7)), None);
    if w > least {
        label(&mut ui.under, x + 24.0 * s, cy, says, (Font::Ui, size, BAR_MUTED), Some(words + s));
    }
    w + GAP * s
}

/// A target or the request: its letter, what it is, and what can be done with
/// it. While a third pick waits, all of a target is a button that has it
/// replaced. Once the draft was `given` to an agent it only says what the
/// agent was told of.
fn chip(ui: &mut Ui, part: Part, c: &Chip, (asks, given): (bool, bool), (x, cy): (f32, f32), most: f32) -> f32 {
    let (s, size) = (ui.s, 12.0 * ui.s);
    let ((sign, tint), (whole, remove)) = (sign(part), chip_hits(part));
    let pad = 8.0 * s;
    let letter = match part {
        Part::Target(_) => LETTER * s,
        Part::Request => ui.width(sign, Font::UiBold, size) + 2.0 * pad,
    };
    let buttons = if asks || given { 0.0 } else { BUTTON * s * (1.0 + c.around.is_some() as u8 as f32) };
    let note = match (c.gone, c.lines) {
        (true, _) => "gone".to_string(),
        (_, n) if n > 1 => format!("{n} lines"),
        _ => String::new(),
    };
    let note_w = if note.is_empty() { 0.0 } else { ui.width(&note, Font::Ui, 11.0 * s) + pad };
    let bare = letter + buttons + 4.0 * s;
    if most < letter {
        return 0.0;
    }
    // The words give way first, then the note, then the buttons.
    let words = ui.width(&c.label, Font::UiMedium, size).min(LABEL_W * s);
    let (words, note_w, buttons) = match most - bare {
        rest if rest >= note_w + pad + words.min(LABEL_LEAST * s) => (words.min(rest - note_w - pad), note_w, buttons),
        rest if rest >= pad + LABEL_LEAST * s => (words.min(rest - pad), 0.0, buttons),
        rest if rest >= 0.0 => (0.0, 0.0, buttons),
        _ => (0.0, 0.0, 0.0),
    };
    let after = if words > 0.0 { words + pad } else { 0.0 };
    let w = (letter + after + note_w + buttons + if buttons > 0.0 { 4.0 * s } else { 0.0 }).min(most);
    let r = Rect::new(x, cy - PIECE_H * s / 2.0, w, PIECE_H * s);
    let over = ui.hover == whole;
    let tint = if asks { ORANGE } else { tint };
    framed(&mut ui.under, r, 7.0 * s, faint(tint, if over { 0.26 } else { 0.14 }), faint(tint, if over { 0.9 } else { 0.5 }), ui.hair);
    ui.hits.push((r, whole));
    label(&mut ui.under, x + pad, cy, sign, (Font::UiBold, size, tint), None);
    let mut at = x + letter;
    if words > 0.0 {
        let text = ellipsize(ui, &c.label, Font::UiMedium, size, words);
        label(&mut ui.under, at, cy, text, (Font::UiMedium, size, if c.gone { BAR_MUTED } else { BAR_TEXT }), Some(words + s));
        at += after;
    }
    if note_w > 0.0 {
        label(&mut ui.under, at, cy, note, (Font::Ui, 11.0 * s, if c.gone { RED } else { BAR_MUTED }), Some(note_w));
        at += note_w;
    }
    if buttons > 0.0 {
        let square = |x: f32| Rect::new(x, cy - BUTTON * s / 2.0, BUTTON * s, BUTTON * s);
        if let (Some(on), Part::Target(slot)) = (c.around, part) {
            let (b, hit) = (square(at), Hit::PilotAround(slot));
            button(ui, b, hit);
            let ink = if on { MINT } else if ui.hover == hit { BRIGHT } else { BAR_MUTED };
            let tw = ui.width("±", Font::UiMedium, 14.0 * s);
            label(&mut ui.under, b.x + (b.w - tw) / 2.0, cy, "±", (Font::UiMedium, 14.0 * s, ink), None);
            at += BUTTON * s;
        }
        let (b, hit) = (square(at), remove);
        button(ui, b, hit);
        close_icon(&mut ui.under, b, s, if ui.hover == hit { BRIGHT } else { BAR_MUTED });
    }
    w + GAP * s
}

/// Draws what is pointed at on `layer`, after what that is. It takes no
/// clicks: they pick. The letters are left out where `clear` refuses them, as
/// what is drawn there later would have them show through. Gives where the words
/// of the agent are.
pub(super) fn outlines(ui: &mut Ui, v: &PilotView, layer: Layer, clear: &dyn Fn(Rect) -> bool) -> Vec<Rect> {
    let candidate = (white(0.07), white(0.5), ui.hair);
    let pinned = |c: Rgba| (faint(c, 0.16), faint(c, 0.95), 1.5 * ui.s);
    let picked = v.outlines.iter().map(|o| (o, o.slot.map_or(candidate, |slot| pinned(color(slot)))));
    let all: Vec<_> = v.over.iter().map(|o| (o, candidate)).chain(v.waits.iter().map(|o| (o, pinned(ORANGE)))).chain(picked).collect();
    for (o, look) in all.into_iter().filter(|(o, _)| o.on == layer) {
        outline(ui, o, look, clear);
    }
    ghost::draw(ui, v, layer, clear)
}

/// The same for each page that has something pointed at: what goes in the
/// view over it.
pub(super) fn over_pages(ui: &mut Ui, v: &PilotView) -> Vec<(u64, Vec<Prim>)> {
    let layers = v.over.iter().chain(&v.waits).chain(&v.outlines).map(|o| o.on).chain(v.ghosts.iter().map(|g| g.on));
    let mut pages: Vec<u64> = layers.filter_map(|on| if let Layer::Page(id) = on { Some(id) } else { None }).collect();
    pages.sort_unstable();
    pages.dedup();
    let drawn = |id: u64| {
        let window = std::mem::take(&mut ui.over);
        outlines(ui, v, Layer::Page(id), &|_| true);
        (id, std::mem::replace(&mut ui.over, window))
    };
    pages.into_iter().map(drawn).collect()
}

/// What `over_pages` has for the page of pane `id`, without the rest of the
/// window.
pub fn over_page(v: &PilotView, id: u64, scale: f32, m: &mut dyn Measure) -> Vec<Prim> {
    let s = scale.max(0.1);
    let mut ui = Ui { s, hair: s.round().max(1.0), hover: Hit::None, m, under: Vec::new(), over: Vec::new(), hits: Vec::new(), caret: None };
    outlines(&mut ui, v, Layer::Page(id), &|_| true);
    ui.over
}

impl PilotView {
    /// Whether nothing is another thing in `now` but what is drawn over the page
    /// of pane `id`.
    pub fn only_over(&self, now: &PilotView, id: u64) -> bool {
        let page = Layer::Page(id);
        let rest = |v: &PilotView| {
            let mut v = v.clone();
            v.outlines.retain(|o| o.on != page);
            v.ghosts.retain(|g| g.on != page);
            v.over = v.over.filter(|o| o.on != page);
            v.waits = v.waits.filter(|o| o.on != page);
            v
        };
        !ghost::goes_on(self, page) && !ghost::goes_on(now, page) && rest(self) == rest(now)
    }
}

/// Draws one, in its fill, its border and the width of that.
fn outline(ui: &mut Ui, o: &Outline, (fill, border, width): (Rgba, Rgba, f32), clear: &dyn Fn(Rect) -> bool) {
    let s = ui.s;
    let Some(frame) = around(&o.rows, 4.0 * s, 1.0 * s) else {
        return;
    };
    for row in &o.rows {
        quad(&mut ui.over, *row, 2.0 * s, fill);
    }
    framed(&mut ui.over, frame, 4.0 * s, NONE, border, width);
    let Some(slot) = o.slot else {
        return;
    };
    let tag = tag_place(frame, o.pane, s);
    if clear(tag) {
        if o.on == Layer::Git {
            cut_covered_labels(ui, ui.over.len(), &[tag]);
        }
        let size = 10.5 * s;
        let tw = ui.width(slot.letter(), Font::UiBold, size);
        quad(&mut ui.over, tag, 4.0 * s, color(slot));
        label(&mut ui.over, tag.x + (tag.w - tw) / 2.0, tag.y + tag.h / 2.0, slot.letter(), (Font::UiBold, size, BAR_INK), None);
    }
}

/// The least rect with all of `rows` in it, and as much more on each side.
fn around(rows: &[Rect], dx: f32, dy: f32) -> Option<Rect> {
    let all = rows.iter().copied().reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        Rect::new(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y)
    })?;
    Some(Rect::new(all.x - dx, all.y - dy, all.w + 2.0 * dx, all.h + 2.0 * dy))
}

/// Where the letter of a target goes: after its first row, else over its
/// end, else under it; in its pane, and never on its text.
fn tag_place(frame: Rect, pane: Rect, s: f32) -> Rect {
    let (w, h) = (16.0 * s, 15.0 * s);
    let right = frame.x + frame.w;
    if right + 4.0 * s + w <= pane.x + pane.w {
        return Rect::new(right + 4.0 * s, frame.y.max(pane.y), w, h);
    }
    let x = (right - w).min(pane.x + pane.w - w);
    let y = if frame.y - h >= pane.y { frame.y - h } else { frame.y + frame.h };
    Rect::new(x, y, w, h)
}

#[cfg(test)]
pub(crate) mod tests;
