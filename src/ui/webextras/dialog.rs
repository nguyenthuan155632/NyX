use super::*;

// A page's dialogs ----------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub enum DialogKind {
    #[default]
    Alert,
    Confirm,
    /// With the text typed so far, which starts as what the page suggests.
    Prompt(TabEdit),
    /// Whether to leave the page. NyX's own words, not the page's.
    Leave,
}

/// What a page says or asks with `alert`, `confirm` or `prompt`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dialog {
    pub host: String,
    pub message: String,
    pub kind: DialogKind,
    /// The box "Stop this page asking", ticked or not, when it is offered.
    pub stop: Option<bool>,
}

pub(super) const CANCEL: Button = Button { glyph: None, label: "Cancel", keys: "Esc", look: Look::Outline(TEXT), hit: UiHit::WebDeny };
const OK: Button = Button { glyph: None, label: "OK", keys: "↩", look: Look::Outline(MINT), hit: UiHit::WebOnce };
const STAY: Button = Button { label: "Stay", ..CANCEL };
const LEAVE: Button = Button { label: "Leave", ..OK };
const STOP: &str = "Stop this page asking";

/// A dialog laid out for a width, from its own top left corner.
struct DialogPlan {
    h: f32,
    title: Runs,
    lines: Vec<Runs>,
    lines_y: f32,
    field: Option<Rect>,
    tick: Option<Rect>,
    buttons: Vec<(Rect, Button, Hit)>,
}

/// `message` in at most `cap` lines, ended with "…" when there is more. The
/// page's own line breaks stay, but no more than one empty line in a row.
fn message_lines(ui: &mut Ui, message: &str, max: f32, cap: usize) -> Vec<Runs> {
    let mut out: Vec<Runs> = Vec::new();
    if cap == 0 {
        return out;
    }
    let style = (Font::Ui, 13.0 * ui.s, TEXT);
    let message = head(message.trim(), MESSAGE_CHARS);
    let mut more = false;
    for line in message.lines() {
        if out.len() == cap {
            more = true;
            break;
        }
        let line = clean(line);
        let line = line.trim_end();
        if line.is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(Runs::new());
            }
            continue;
        }
        let (lines, left) = wrap(ui, &vec![(line.to_string(), style)], max, cap - out.len(), false);
        out.extend(lines);
        if left > 0 {
            more = true;
            break;
        }
    }
    if more && let Some(line) = out.last_mut() {
        match line.last_mut() {
            Some((t, _)) => {
                let end = t.trim_end().len();
                t.truncate(end);
                t.push('…');
            }
            None => line.push(("…".to_string(), style)),
        }
    }
    out
}

/// The dialog in `w`, with as many lines of its message as go in `max_h`;
/// `None` when not even its buttons and one line of it do: nobody is asked
/// a question without its words.
fn dialog_plan(ui: &mut Ui, w: f32, max_h: f32, v: &Dialog) -> Option<DialogPlan> {
    let s = ui.s;
    if w < LEAST_W * s {
        return None;
    }
    let (pad, inner) = (PAD * s, w - 2.0 * PAD * s);
    let (word, mono) = ((Font::UiMedium, 15.0 * s, TEXT), (Font::MonoBold, 15.0 * 0.94 * s, TEXT));
    let host = clean(&v.host);
    let title: Runs = if v.kind == DialogKind::Leave {
        vec![("Leave this page?".to_string(), word)]
    } else if host.trim().is_empty() {
        vec![("This page says".to_string(), word)]
    } else {
        let says = " says";
        let room = inner - ui.width(says, word.0, word.1);
        vec![(keep_end(ui, &host, mono.0, mono.1, room), mono), (says.to_string(), word)]
    };
    let answers: &[(Button, Hit)] = match v.kind {
        DialogKind::Alert => &[(OK, Hit::DialogOk)],
        DialogKind::Leave => &[(STAY, Hit::DialogCancel), (LEAVE, Hit::DialogOk)],
        DialogKind::Confirm | DialogKind::Prompt(_) => &[(CANCEL, Hit::DialogCancel), (OK, Hit::DialogOk)],
    };
    let buttons: Vec<Button> = answers.iter().map(|a| a.0).collect();
    let (rects, buttons_h) = answer_rows(ui, w, &buttons);
    let tick_w = 23.0 * s + ui.width(STOP, Font::Ui, 13.0 * s);
    // Beside the buttons when it fits there, else on a line of its own.
    let beside = rects.iter().all(|r| r.y == 0.0 && r.x - 14.0 * s - pad >= tick_w);
    let least = usize::from(!message_lines(ui, &v.message, inner, 1).is_empty());
    for cap in (least..=MESSAGE_LINES).rev() {
        let lines = message_lines(ui, &v.message, inner, cap);
        let mut h = (TOP + LINE) * s;
        let mut lines_y = h;
        if !lines.is_empty() {
            h += 5.0 * s;
            lines_y = h;
            h += lines.len() as f32 * LINE * s;
        }
        let mut field = None;
        if matches!(v.kind, DialogKind::Prompt(_)) {
            h += 8.0 * s;
            field = Some(Rect::new(pad, h, inner, FIELD_H * s));
            h += FIELD_H * s;
        }
        h += 12.0 * s;
        let mut tick = None;
        if v.stop.is_some() {
            if beside {
                tick = Some(Rect::new(pad, h + (BUTTON_H - TICK_ROW) / 2.0 * s, tick_w, TICK_ROW * s));
            } else {
                tick = Some(Rect::new(pad, h, tick_w.min(inner), TICK_ROW * s));
                h += (TICK_ROW + 8.0) * s;
            }
        }
        let placed = rects.iter().zip(answers).map(|(r, a)| (Rect { y: r.y + h, ..*r }, a.0, a.1)).collect();
        h = (h + buttons_h + TOP * s).ceil();
        if h <= max_h + 0.5 {
            return Some(DialogPlan { h, title, lines, lines_y, field, tick, buttons: placed });
        }
    }
    None
}

/// 0 when the pane is too small to answer the dialog in: the page waits, so
/// the app must answer it then, or give it more room.
pub(in crate::ui) fn dialog_height(ui: &mut Ui, w: f32, max_h: f32, v: &Dialog) -> f32 {
    dialog_plan(ui, w, max_h, v).map_or(0.0, |p| p.h)
}

/// `focused`: the pane has the keyboard, so the buttons' keys work.
pub(in crate::ui) fn draw_dialog(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, v: &Dialog, hover: Hit, focused: bool) -> Hits {
    let (s, hair) = (ui.s, ui.hair);
    let mut hits = Hits::new();
    let Some(plan) = dialog_plan(ui, r.w, r.h, v) else {
        return hits;
    };
    quad(out, r, 0.0, SURFACE_2);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    let at = |b: Rect| Rect { x: b.x + r.x, y: b.y + r.y, ..b };
    let (x, max) = (r.x + PAD * s, r.w - 2.0 * PAD * s);
    draw_runs(ui, out, x, r.y + (TOP + LINE / 2.0) * s, &plan.title, max);
    for (k, line) in plan.lines.iter().enumerate() {
        draw_runs(ui, out, x, r.y + plan.lines_y + (k as f32 + 0.5) * LINE * s, line, max);
    }
    if let (Some(b), DialogKind::Prompt(edit)) = (plan.field, &v.kind) {
        field(ui, out, &mut hits, edit, at(b), (Hit::DialogField, focused), "");
    }
    if let (Some(b), Some(on)) = (plan.tick, v.stop) {
        tick_box(ui, out, &mut hits, at(b), STOP, on, (Hit::DialogStop, hover));
    }
    for (b, button, hit) in plan.buttons {
        answer(ui, out, &mut hits, &button, at(b), (Some(hit), hover), focused);
    }
    hits
}

/// A box to tick and its words, `r` all of it.
pub(super) fn tick_box(ui: &mut Ui, out: &mut Vec<Prim>, hits: &mut Hits, r: Rect, label: &str, on: bool, (hit, hover): (Hit, Hit)) {
    let s = ui.s;
    let cy = r.y + r.h / 2.0;
    checkbox(out, r.x, cy, on, s);
    let c = if hover == hit { TEXT } else { TEXT_2 };
    text_cut(ui, out, r.x + 23.0 * s, cy, label, (Font::Ui, 13.0 * s, c), r.w - 23.0 * s);
    hits.push((r, hit));
}
