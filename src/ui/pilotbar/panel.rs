//! What Pilot shows of a draft over the panes, above its strip: the text of
//! the target under the pointer, all that goes to an agent, or the text of a
//! target while the person changes it. Each shows exactly what is shared.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use super::*;
use crate::gitpanel::textarea::TextArea;
use crate::pilot::AgentKind;
use crate::ui::statusbar::agent_color;

#[derive(Clone, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub struct Share {
    pub slot: Slot,
    pub text: String,
    /// What is said of it after it: that it is not all.
    pub note: Option<String>,
    /// See `Chip::around`.
    pub around: Option<bool>,
    /// The native views it keeps off: they would hide it.
    pub views: Vec<Rect>,
}

/// What stays over the panes until it is closed. The native views are away
/// while it is there (see `Win::all_covered`).
#[derive(Clone, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub enum Panel {
    /// All that goes to the agent `to`.
    Review {
        text: String,
        kind: AgentKind,
        to: String,
        /// Why it was not inserted, and whether another try can go well.
        refused: Option<(&'static str, bool)>,
        /// Some of what was refused is in the agent's prompt already.
        part: bool,
        /// It is on its way there.
        goes: bool,
        /// The first row shown.
        top: usize,
    },
    /// The text of a target, or of the request.
    Change { part: Part, field: TextArea, changed: bool },
}

const WIDTH: f32 = 680.0;
const PAD: f32 = 12.0;
/// Height of a row, in points.
pub const LINE: f32 = 17.0;
const SIZE: f32 = 12.0;
const HEAD: f32 = 11.5;

/// How many rows a review has, and how many of them show.
pub type Rows = (usize, usize);

/// Draws what there is to show; where, and the rows of a review.
pub(in crate::ui) fn over(ui: &mut Ui, st: &UiState, v: &PilotView) -> Option<(Rect, Option<Rows>)> {
    match &v.panel {
        // A menu or a palette is over it, and closes first.
        Some(_) if menu::open(st).is_some() || st.palette() => None,
        Some(Panel::Review { text, kind, to, refused, part, goes, top }) => review(ui, st, text, (*kind, to, *goes), refused.map(|(why, again)| (why, again, *part)), *top).map(|(r, rows)| (r, Some(rows))),
        Some(Panel::Change { part, field, .. }) => change(ui, st, *part, field).map(|r| (r, None)),
        None => share(ui, st, v).map(|r| (r, None)),
    }
}

/// How wide the text of a panel is, and how many lines of it fit with `heads`
/// lines over it; `None` when the window is too small for any.
fn room(st: &UiState, s: f32, heads: usize) -> Option<(f32, usize)> {
    let area = content_rect(st.width, st.height, s);
    let w = (WIDTH * s).min(area.w - 2.0 * PAD * s) - 2.0 * PAD * s;
    let most = ((area.h - 3.0 * PAD * s) / (LINE * s)) as usize;
    (w > 0.0 && most >= heads + 2).then(|| (w, most - heads))
}

/// The frame for `lines` lines `w` wide over the strip, from `x` if it fits.
fn frame(st: &UiState, s: f32, x: f32, w: f32, lines: usize) -> Rect {
    let (w, h) = (w + 2.0 * PAD * s, 2.0 * PAD * s + LINE * s * lines as f32);
    Rect::new(x.min(st.width - PAD * s - w).max(PAD * s), bar_rect(st, s).y - 6.0 * s - h, w, h)
}

/// Draws the frame and the lines over the text. Gives where the next line
/// is, from its left end and its middle.
fn head(ui: &mut Ui, r: Rect, tint: Rgba, lines: &[(String, Rgba)]) -> (f32, f32) {
    let s = ui.s;
    framed(&mut ui.over, r, 10.0 * s, rgb(0x141823, 0.98), faint(tint, 0.6), ui.hair);
    let (x, w) = (r.x + PAD * s, r.w - 2.0 * PAD * s);
    let mut cy = r.y + (PAD + LINE / 2.0) * s;
    for (words, ink) in lines {
        let words = ellipsize(ui, words, Font::UiMedium, HEAD * s, w);
        label(&mut ui.over, x, cy, words, (Font::UiMedium, HEAD * s, *ink), Some(w));
        cy += LINE * s;
    }
    (x, cy)
}

fn mono(ui: &mut Ui, (x, cy): (f32, f32), w: f32, text: &str) {
    let s = ui.s;
    label(&mut ui.over, x, cy, text, (Font::Mono, SIZE * s, TEXT), Some(w));
}

/// All that goes to an agent. What does not fit can be scrolled to.
fn review(ui: &mut Ui, st: &UiState, text: &str, (kind, to, goes): (AgentKind, &str, bool), refused: Option<(&str, bool, bool)>, top: usize) -> Option<(Rect, Rows)> {
    let s = ui.s;
    let tint = if refused.is_some() { RED } else { agent_color(kind.program()) };
    let heads = match refused {
        None if goes => [format!("This goes into the prompt of {to}, exactly like this"), "It is on its way: the agent has not read all of it yet. ⇧⌘P closes Pilot".into()],
        None => [format!("This goes into the prompt of {to}, exactly like this"), "↩ inserts it, and you send it there. Esc goes back to the draft".into()],
        Some((why, _, true)) => {
            [format!("Not inserted: {to} {why}"), "The draft is kept. Take out the part that is in the prompt already, then try again".into()]
        }
        Some((why, again, false)) => {
            [format!("Not inserted: {to} {why}"), format!("The draft is kept. Copy it, or {}", if again { "try again" } else { "choose another agent" })]
        }
    };
    let (w, most) = room(st, s, heads.len())?;
    let rows = wrapped(ui, text, SIZE * s, w, usize::MAX);
    // One line says that there is more.
    let shown = if rows.len() > most { most - 1 } else { rows.len() };
    let top = top.min(rows.len() - shown);
    let lines = heads.len() + shown + (rows.len() > shown) as usize;
    let r = frame(st, s, f32::MAX, w, lines);
    let [first, second] = heads;
    let (x, mut cy) = head(ui, r, tint, &[(first, tint), (second, DIM)]);
    for row in &rows[top..top + shown] {
        mono(ui, (x, cy), w, &text[row.clone()]);
        cy += LINE * s;
    }
    if rows.len() > shown {
        let more = format!("Lines {} to {} of {}: scroll to read the rest", top + 1, top + shown, rows.len());
        label(&mut ui.over, x, cy, more, (Font::UiMedium, HEAD * s, ORANGE), Some(w));
    }
    ui.hits.push((r, Hit::Pilot));
    Some((r, (rows.len(), shown)))
}

/// The text of a target or of the request as a field, over its chip.
fn change(ui: &mut Ui, st: &UiState, part: Part, field: &TextArea) -> Option<Rect> {
    let s = ui.s;
    let (sign, tint) = sign(part);
    let heads = [
        (format!("{sign} · only this is shared of it. Take out or change what you like"), tint),
        ("Esc or ⌘↩ when it is as it should be. ⌘⌫ takes a line out up to the caret".into(), DIM),
    ];
    let (w, most) = room(st, s, heads.len())?;
    // What is composed is shown where it would go.
    let mut text = field.text.clone();
    text.insert_str(field.cursor, &field.preedit);
    let (from, caret) = (field.cursor, field.cursor + field.preedit.len());
    let rows = wrapped(ui, &text, SIZE * s, w, usize::MAX);
    let on = rows.iter().rposition(|row| row.start <= caret).unwrap_or(0);
    let shown = rows.len().min(most);
    let top = (on + 1).saturating_sub(shown);
    let r = frame(st, s, chip_at(ui, chip_hits(part).0).map_or(0.0, |c| c.x), w, heads.len() + shown);
    let (x, mut cy) = head(ui, r, tint, &heads);
    ui.hits.push((r, Hit::Pilot));
    for (i, row) in rows.iter().enumerate().skip(top).take(shown) {
        let line = Rect::new(x, cy - LINE * s / 2.0, w, LINE * s);
        let at = |ui: &mut Ui, byte: usize| x + ui.width(&text[row.start..byte.clamp(row.start, row.end)], Font::Mono, SIZE * s).min(w);
        if field.all && !row.is_empty() {
            let end = at(ui, row.end);
            quad(&mut ui.over, Rect::new(x, line.y, end - x, line.h), 2.0 * s, mint(0.32));
        }
        if from < caret && from < row.end && caret > row.start {
            let (a, b) = (at(ui, from), at(ui, caret));
            quad(&mut ui.over, Rect::new(a, cy + 7.0 * s, b - a, s), 0.0, BRIGHT);
        }
        mono(ui, (x, cy), w, &text[row.clone()]);
        if i == on {
            let caret = Rect::new(at(ui, caret), cy - 7.0 * s, 1.5 * s, 14.0 * s);
            quad(&mut ui.over, caret, 0.0, MINT);
            ui.caret = Some(caret);
        }
        if field.preedit.is_empty() {
            ui.hits.push((line, Hit::PilotLine(row.end)));
        }
        cy += LINE * s;
    }
    Some(r)
}

fn chip_at(ui: &Ui, chip: Hit) -> Option<Rect> {
    ui.hits.iter().rev().find(|(_, hit)| *hit == chip).map(|(r, _)| *r)
}

/// The text of the target under the pointer, over its chip. It is gone once
/// the pointer is, and takes no clicks.
fn share(ui: &mut Ui, st: &UiState, v: &PilotView) -> Option<Rect> {
    let sh = v.share.as_ref()?;
    let s = ui.s;
    let chip = chip_at(ui, Hit::PilotChip(sh.slot))?;
    let (w, most) = room(st, s, 1)?;
    let mut rows: Vec<String> = wrapped(ui, &sh.text, SIZE * s, w, most).into_iter().map(|row| sh.text[row].to_string()).collect();
    if sh.text.is_empty() {
        rows.clear();
    }
    rows.extend(sh.note.clone());
    if rows.len() > most {
        // One more than fits: the last row says so.
        rows.truncate(most - 1);
        rows.push("… and more, which does not fit here".into());
    }
    // Over its chip, or over a pane where no page would hide it.
    let full = w + 2.0 * PAD * s;
    let starts = std::iter::once(chip.x).chain(st.panes.iter().map(|p| p.rect.x + PAD * s)).chain(st.panes.iter().map(|p| p.rect.x + p.rect.w - full));
    let r = starts.map(|x| frame(st, s, x, w, rows.len() + 1)).find(|r| !sh.views.iter().any(|view| overlaps(view, r)))?;
    let around = match sh.around {
        Some(false) => " · ± adds the lines around it",
        Some(true) => " · ± leaves only its line",
        None => "",
    };
    let words = match v.goes {
        Goes::Given(..) => format!("{} · this was shared", sh.slot.letter()),
        _ => format!("{} · shared exactly like this{around} · click to change it", sh.slot.letter()),
    };
    let (x, mut cy) = head(ui, r, color(sh.slot), &[(words, color(sh.slot))]);
    for row in rows {
        mono(ui, (x, cy), w, &row);
        cy += LINE * s;
    }
    Some(r)
}

/// `text` in rows no wider than `max`, by their bytes, one more than `most`
/// at most: nothing of a long line is left out, as it is shared too.
fn wrapped(ui: &mut Ui, text: &str, size: f32, max: f32, most: usize) -> Vec<Range<usize>> {
    /// More characters than any row has.
    const ROW: usize = 512;
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        loop {
            if rows.len() > most {
                return rows;
            }
            let rest = &text[start..end];
            let ends: Vec<usize> = rest.grapheme_indices(true).take(ROW).map(|(i, g)| i + g.len()).collect();
            let fit = ends.partition_point(|&end| ui.width(&rest[..end], Font::Mono, size) <= max).max(1);
            let to = start + ends.get(fit - 1).copied().unwrap_or(0);
            rows.push(start..to);
            start = to;
            if start == end {
                break;
            }
        }
        start = end + 1;
    }
    rows
}
