//! The panel that pairs a phone: the code to type and the same as a QR code,
//! and the phones that are paired, each with a button that removes it.

use super::*;
use crate::remote::panel::{CONTROL, Code, Deed, Panel, Phone, SEE_PAGES, SEE_SCREEN, SEND_PICTURES, Shown, Status, Talk};
use crate::remote::qr::{QUIET, Qr};

// Design sizes, CSS px.
const PANEL_W: f32 = 460.0;
const PAD: f32 = 16.0;
const HEAD_H: f32 = 40.0;
const LINE_H: f32 = 18.0;
/// The white square with the QR code.
const QR_W: f32 = 176.0;
const ROW_H: f32 = 48.0;
const BUTTON_H: f32 = 26.0;
/// The line over the phones.
const LABEL_H: f32 = 32.0;
/// The code and what is said with it, without a QR code beside it.
const CODE_H: f32 = 118.0;
/// The agent of the pane, and whether phones have it.
const TALK_H: f32 = 56.0;
/// What phones may look at, control and send: four switches.
const SIGHTS_H: f32 = 124.0;
/// How much of the width is left to the code beside a QR code.
const CODE_W: f32 = 150.0;
const PANEL: Rgba = rgb(0x121726, 0.96);

const HOW: &str = "On the phone, with Tailscale on: open NyX and type this code, or scan it.";
const HOW_TYPED: &str = "On the phone, with Tailscale on: open NyX and type this code.";
const OFF: &str = "The remote is off: no phone can reach NyX. Turn it on to pair a phone, and to follow and answer your agents from it.";
const ASKING: &str = "Asking Tailscale for the way to this Mac …";
const ELSEWHERE: &str = "Another NyX runs on this Mac, and the phones are with that one.";
const STILL: &str = "The phones that are paired still get in.";
const NONE_YET: &str = "No phone is paired yet.";

/// Draws it under the title bar, and says where.
pub(super) fn panel(ui: &mut Ui, st: &UiState, panel: Panel, shown: &Shown) -> Rect {
    let (s, hair) = (ui.s, ui.hair);
    let w = (PANEL_W * s).min(st.width - 16.0 * s).max(0.0);
    let x = (st.width - 14.0 * s - w).max(0.0);
    let y = TITLE_H * s + 6.0 * s;
    let inner = Rect::new(x + PAD * s, y, (w - 2.0 * PAD * s).max(0.0), 0.0);
    let area = (st.height - y - 8.0 * s).max(0.0);

    let why = match &shown.status {
        Status::On => None,
        Status::Off => Some(OFF),
        Status::Asking => Some(ASKING),
        Status::Waiting(why) => Some(why.as_str()),
        Status::Failed(why) => Some(why.as_str()),
        Status::Elsewhere => Some(ELSEWHERE),
    };
    let said = shown.said.as_deref().map_or(Vec::new(), |said| sidebar::wrap(ui, said, Font::UiMedium, 12.5 * s, inner.w, 3));
    let said_h = if said.is_empty() { 0.0 } else { (said.len() as f32 * LINE_H + 8.0) * s };
    let lines = why.map_or(Vec::new(), |why| sidebar::wrap(ui, why, Font::Ui, 12.5 * s, inner.w, 6));
    // A low window goes without the QR code, and then without the lines that only
    // explain: the code can be typed, and one phone shows.
    let least = said_h + (HEAD_H + 12.0 + ROW_H + 8.0 + 8.0 + BUTTON_H + 10.0 + LABEL_H + CODE_H) * s;
    let talk = shown.talk.as_ref().filter(|_| why.is_none() && least + TALK_H * s <= area);
    let talk_h = if talk.is_some() { TALK_H * s } else { 0.0 };
    let sights = why.is_none() && least + talk_h + SIGHTS_H * s <= area;
    let sights_h = if sights { SIGHTS_H * s } else { 0.0 };
    let around = said_h + talk_h + sights_h + (HEAD_H + 12.0 + ROW_H + 8.0) * s;
    let lines_h = (8.0 + BUTTON_H + 10.0 + LABEL_H) * s;
    let scans = shown.paused.is_none() && inner.w >= (QR_W + 16.0 + CODE_W) * s && around + lines_h + QR_W * s <= area;
    let explains = around + lines_h + CODE_H * s <= area;
    let code_h = if scans { QR_W } else { CODE_H } * s;
    let lines_h = if explains { lines_h } else { 12.0 * s };
    // The phones that find no room are said to be there, and the lit one shows.
    let above = if why.is_some() { (lines.len() as f32 * LINE_H + 24.0) * s } else { 12.0 * s + code_h + lines_h } + HEAD_H * s + said_h;
    let turns_on = matches!(shown.status, Status::Off | Status::Failed(_));
    let n = shown.phones.len();
    let room = (((area - above - talk_h - sights_h - 8.0 * s) / (ROW_H * s)).floor().max(1.0) as usize).min(n);
    let below = match (why, n) {
        (Some(_), _) if turns_on => (BUTTON_H + 14.0) * s,
        (Some(_), _) => 0.0,
        (None, 0) => 34.0 * s,
        (None, _) => (room as f32 * ROW_H + 8.0) * s,
    };
    let frame = Rect::new(x, y, w, above + below + talk_h + sights_h);
    framed(&mut ui.over, frame, 14.0 * s, PANEL, white(0.16), hair);
    ui.hits.push((frame, Hit::Phone));

    let cy = y + HEAD_H * s / 2.0;
    label(&mut ui.over, inner.x, cy, "PHONES", (Font::UiMedium, 12.0 * s, BRIGHT), Some(inner.w));
    if matches!(shown.status, Status::On | Status::Asking | Status::Waiting(_)) {
        button(ui, Deed::TurnOff, "", inner.x + inner.w, cy, TEXT);
    }
    let mut y = y + HEAD_H * s;
    quad(&mut ui.over, Rect::new(x, y - hair, w, hair), 0.0, white(0.09));
    y += 12.0 * s;
    for line in said {
        label(&mut ui.over, inner.x, y + LINE_H * s / 2.0, line, (Font::UiMedium, 12.5 * s, MINT), Some(inner.w));
        y += LINE_H * s;
    }
    if said_h > 0.0 {
        y += 8.0 * s;
    }
    if why.is_some() {
        let ink = if matches!(shown.status, Status::Failed(_) | Status::Waiting(_)) { ORANGE } else { STATUS };
        for line in lines {
            label(&mut ui.over, inner.x, y + LINE_H * s / 2.0, line, (Font::Ui, 12.5 * s, ink), Some(inner.w));
            y += LINE_H * s;
        }
        if turns_on {
            let w = button_width(ui, Deed::TurnOn.says(), "↩");
            button(ui, Deed::TurnOn, "↩", inner.x + w, y + (8.0 + BUTTON_H / 2.0) * s, MINT);
        }
        return frame;
    }

    if let Some(code) = &shown.code {
        draw_code(ui, code, Rect { y, h: code_h, ..inner }, scans);
    } else if let Some(paused) = &shown.paused {
        let mut y = y + 4.0 * s;
        for (text, ink) in [(paused.as_str(), ORANGE), (STILL, STATUS)] {
            for line in sidebar::wrap(ui, text, Font::Ui, 12.5 * s, inner.w, 3) {
                label(&mut ui.over, inner.x, y + LINE_H * s / 2.0, line, (Font::Ui, 12.5 * s, ink), Some(inner.w));
                y += LINE_H * s;
            }
        }
    }
    y += code_h;
    let list = y + lines_h;
    if explains {
        let cy = y + (8.0 + BUTTON_H / 2.0) * s;
        // A link has the code in it.
        let end = inner.x + inner.w;
        let room = if shown.paused.is_none() { button(ui, Deed::CopyLink, "⌘C", end, cy, TEXT) - 12.0 * s } else { end } - inner.x;
        let place = ellipsize(ui, &format!("Address: {}", shown.place), Font::Ui, 11.5 * s, room.max(0.0));
        label(&mut ui.over, inner.x, cy, place, (Font::Ui, 11.5 * s, STATUS), Some(room.max(0.0)));
        y += (8.0 + BUTTON_H + 10.0) * s;
    }
    quad(&mut ui.over, Rect::new(x, y, w, hair), 0.0, white(0.09));

    // Those before the lit one go when it would be out of sight.
    let lit = shown.phones.iter().position(|phone| panel.is_lit(phone.id)).unwrap_or(0);
    let top = (lit + 1).saturating_sub(room).min(n - room);
    let head = match n - room {
        0 => "PAIRED PHONES".to_string(),
        more => format!("PAIRED PHONES · {more} more with ↑ ↓"),
    };
    if explains {
        label(&mut ui.over, inner.x, y + LABEL_H * s / 2.0, head, (Font::UiMedium, 11.0 * s, DIM), Some(inner.w));
    }
    let mut y = if explains { list } else { list - 6.0 * s };
    if n == 0 {
        label(&mut ui.over, inner.x, y + 10.0 * s, NONE_YET, (Font::Ui, 12.5 * s, MUTED), Some(inner.w));
    }
    for phone in &shown.phones[top..top + room] {
        let r = Rect::new(x + 6.0 * s, y, (w - 12.0 * s).max(0.0), ROW_H * s);
        draw_phone(ui, phone, r, panel);
        y += r.h;
    }
    if let Some(talk) = talk {
        let r = Rect::new(inner.x, frame.y + frame.h - sights_h - talk_h, inner.w, talk_h);
        quad(&mut ui.over, Rect::new(x, r.y, w, hair), 0.0, white(0.09));
        draw_talk(ui, talk, r);
    }
    if sights {
        let r = Rect::new(inner.x, frame.y + frame.h - sights_h, inner.w, sights_h);
        quad(&mut ui.over, Rect::new(x, r.y, w, hair), 0.0, white(0.09));
        draw_sights(ui, shown, r);
    }
    frame
}

/// What phones may look at, control and send, each with a dot that says whether they may
/// now. While one can control this Mac that is said in the place of its switch.
fn draw_sights(ui: &mut Ui, shown: &Shown, r: Rect) {
    let (s, sights) = (ui.s, shown.sights);
    let controls = shown.controls.as_deref();
    let rows = [
        (SEE_PAGES, sights.pages, Deed::Pages(!sights.pages)),
        (SEE_SCREEN, sights.screen, Deed::Screen(!sights.screen)),
        (controls.unwrap_or(CONTROL), sights.control, Deed::Control(!sights.control)),
        (SEND_PICTURES, sights.pictures, Deed::Pictures(!sights.pictures)),
    ];
    for (i, (what, on, deed)) in rows.into_iter().enumerate() {
        let cy = r.y + (20.0 + 28.0 * i as f32) * s;
        let x = r.x + 15.0 * s;
        let room = (button(ui, deed, "", r.x + r.w, cy, TEXT) - 12.0 * s - x).max(0.0);
        let (font, dot, ink) = match (on, controls) {
            (true, Some(says)) if what == says => (Font::UiBold, RED, RED),
            (true, _) => (Font::Ui, MINT, TEXT),
            (false, _) => (Font::Ui, white(0.22), STATUS),
        };
        quad(&mut ui.over, Rect::new(r.x, cy - 3.5 * s, 7.0 * s, 7.0 * s), 3.5 * s, dot);
        let what = ellipsize(ui, what, font, 12.5 * s, room);
        label(&mut ui.over, x, cy, what, (font, 12.5 * s, ink), Some(room));
    }
}

/// Whether the phones have the pane, with its agent.
fn draw_talk(ui: &mut Ui, talk: &Talk, r: Rect) {
    let (s, cy) = (ui.s, r.y + r.h / 2.0);
    let deed = if talk.kept { Deed::Show(talk.pane) } else { Deed::Hide(talk.pane) };
    let room = (button(ui, deed, "", r.x + r.w, cy, TEXT) - 12.0 * s - r.x).max(0.0);
    let name = ellipsize(ui, &talk.name.map_or("This pane".into(), |name| format!("{name} in this pane")), Font::UiMedium, 13.0 * s, room);
    label(&mut ui.over, r.x, cy - 8.5 * s, name, (Font::UiMedium, 13.0 * s, TEXT), Some(room));
    let under = if talk.kept { "Kept on the Mac: phones do not see it" } else { "Phones see and answer it" };
    let under = ellipsize(ui, under, Font::Ui, 12.0 * s, room);
    label(&mut ui.over, r.x, cy + 8.5 * s, under, (Font::Ui, 12.0 * s, if talk.kept { MINT } else { STATUS }), Some(room));
}

/// The code at the left, and the QR code that says the same at the right.
fn draw_code(ui: &mut Ui, code: &Code, r: Rect, scans: bool) {
    let s = ui.s;
    let qr = code.qr.as_deref().filter(|_| scans);
    let left = if qr.is_some() { r.w - (QR_W + 16.0) * s } else { r.w };
    let lines = sidebar::wrap(ui, if qr.is_some() { HOW } else { HOW_TYPED }, Font::Ui, 12.5 * s, left, 4);
    let mut y = r.y + 4.0 * s;
    for line in lines {
        label(&mut ui.over, r.x, y + LINE_H * s / 2.0, line, (Font::Ui, 12.5 * s, STATUS), Some(left));
        y += LINE_H * s;
    }
    // As large as there is room for.
    let one = ui.width(&code.text, Font::MonoBold, 100.0).max(1.0);
    let size = (left / one * 100.0).min(36.0 * s);
    y += 34.0 * s;
    label(&mut ui.over, r.x, y, code.text.as_str(), (Font::MonoBold, size, BRIGHT), None);
    y += 34.0 * s;
    let left_for = format!("Good for {}:{:02}", code.left / 60, code.left % 60);
    let ink = if code.left <= 15 { ORANGE } else { DIM };
    label(&mut ui.over, r.x, y, left_for, (Font::Ui, 12.0 * s, ink), Some(left));
    if let Some(qr) = qr {
        draw_qr(ui, qr, Rect::new(r.x + r.w - QR_W * s, r.y, QR_W * s, QR_W * s));
    }
}

/// Every square is so many whole pixels wide: a camera reads edges.
fn draw_qr(ui: &mut Ui, qr: &Qr, r: Rect) {
    quad(&mut ui.over, r, 8.0 * ui.s, [1.0; 4]);
    let one = (r.w / (qr.size + 2 * QUIET) as f32).floor().max(1.0);
    let inset = ((r.w - one * qr.size as f32) / 2.0).round();
    let (x, y) = (r.x.round() + inset, r.y.round() + inset);
    for &(column, row, squares) in &qr.runs {
        let dark = Rect::new(x + column as f32 * one, y + row as f32 * one, squares as f32 * one, one);
        quad(&mut ui.over, dark, 0.0, rgb(0x000000, 1.0));
    }
}

fn draw_phone(ui: &mut Ui, phone: &Phone, r: Rect, panel: Panel) {
    let (s, asks) = (ui.s, panel.asks == Some(phone.id));
    if asks || panel.is_lit(phone.id) {
        let (fill, edge) = if asks { (white(0.05), RED) } else { (mint(0.14), mint(0.34)) };
        framed(&mut ui.over, r, 10.0 * s, fill, edge, ui.hair);
    }
    let cy = r.y + r.h / 2.0;
    let mut end = r.x + r.w - 10.0 * s;
    if asks {
        end = button(ui, Deed::Keep, "esc", end, cy, TEXT) - 6.0 * s;
        end = button(ui, Deed::Confirm(phone.id), "↩", end, cy, RED);
    } else {
        end = button(ui, Deed::Remove(phone.id), "", end, cy, TEXT);
    }
    let dot = if phone.connected { MINT } else { white(0.22) };
    quad(&mut ui.over, Rect::new(r.x + 10.0 * s, cy - 3.5 * s, 7.0 * s, 7.0 * s), 3.5 * s, dot);
    let x = r.x + 27.0 * s;
    let room = (end - 12.0 * s - x).max(0.0);
    let name = ellipsize(ui, &phone.name, Font::UiMedium, 13.0 * s, room);
    label(&mut ui.over, x, cy - 8.5 * s, name, (Font::UiMedium, 13.0 * s, TEXT), Some(room));
    let under = if asks { "Remove it? It has to pair again then." } else { phone.seen.as_str() };
    let under = ellipsize(ui, under, Font::Ui, 12.0 * s, room);
    label(&mut ui.over, x, cy + 8.5 * s, under, (Font::Ui, 12.0 * s, STATUS), Some(room));
}

fn button_width(ui: &mut Ui, word: &str, keys: &str) -> f32 {
    let s = ui.s;
    let keys_w = if keys.is_empty() { 0.0 } else { 8.0 * s + ui.width(keys, Font::UiMedium, 11.0 * s) };
    20.0 * s + ui.width(word, Font::UiMedium, 12.0 * s) + keys_w
}

/// The button of `deed`, which ends at `end`. Where it starts.
fn button(ui: &mut Ui, deed: Deed, keys: &str, end: f32, cy: f32, ink: Rgba) -> f32 {
    let (s, hit) = (ui.s, Hit::PhoneDo(deed));
    let hover = ui.hover == hit;
    let w = button_width(ui, deed.says(), keys);
    let r = Rect::new(end - w, cy - BUTTON_H * s / 2.0, w, BUTTON_H * s);
    framed(&mut ui.over, r, 7.0 * s, white(if hover { 0.14 } else { 0.07 }), white(if hover { 0.24 } else { 0.12 }), ui.hair);
    label(&mut ui.over, r.x + 10.0 * s, cy, deed.says(), (Font::UiMedium, 12.0 * s, ink), None);
    if !keys.is_empty() {
        let kw = ui.width(keys, Font::UiMedium, 11.0 * s);
        label(&mut ui.over, r.x + w - 10.0 * s - kw, cy, keys, (Font::UiMedium, 11.0 * s, MUTED), Some(kw + 1.0));
    }
    ui.hits.push((r, hit));
    r.x
}
