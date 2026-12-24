use super::*;

// The dock ------------------------------------------------------------------

/// The merge box in `r`: the methods side by side, what blocks merging or
/// that it is ready, and the button.
/// The state's icon, tone and leading word.
fn merge_state(m: &MergeView) -> (Icon, Rgba, String) {
    if let Some((i, t, w)) = &m.state {
        return (*i, tone(*t), w.clone());
    }
    if m.blocked {
        (Icon::Cross, DANGER, "Blocked.".into())
    } else if m.ready {
        (Icon::Check, MINT, "Ready.".into())
    } else {
        (Icon::Warning, widgets::AMBER, "Can merge.".into())
    }
}

/// The folded merge bar in `r`: icon, the word and one line of why (cut;
/// the whole of it is in the open box), the button at the right.
fn merge_bar(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, m: &MergeView) {
    let (s, hair) = (ui.s, ui.hair);
    widgets::hard_shadow(out, r, 10.0 * s, s);
    framed(out, r, 10.0 * s, SURFACE_2, BORDER, hair);
    // The whole bar takes a click (under its button's): it opens the box.
    if m.state.is_none() {
        ui.hits.push((r, Hit::GitAction(m.expand)));
    }
    let pad = 12.0 * s;
    let cy = r.y + r.h / 2.0;
    let x = r.x + pad;
    let mut right = r.x + r.w - pad;
    if m.state.is_some() && !m.button.button.label.is_empty() {
        // A draft's Ready for review, as it is.
        let bw = widgets::button_width(ui, &m.button.button, ButtonSize::Regular);
        if right - bw > x + 60.0 * s {
            action(ui, out, right - bw, cy, &m.button.button, m.button.action, ButtonSize::Regular);
            right -= bw + 12.0 * s;
        }
    } else if m.button.button.disabled && !m.button.button.label.is_empty() {
        // Blocked: the merge button as it is, dim, beside the reason; a
        // click on the bar still opens the box.
        let b = ButtonView { keys: None, ..m.button.button.clone() };
        let bw = widgets::button_width(ui, &b, ButtonSize::Regular);
        if right - bw > x + 60.0 * s {
            widgets::button(ui, out, right - bw, cy, &b, ButtonSize::Regular, false);
            right -= bw + 12.0 * s;
        }
    } else if !m.button.button.label.is_empty() {
        // The method chosen (or auto-merge), and ▾: a click opens the box,
        // where the merge is confirmed.
        let b = ButtonView { label: format!("{} ▾", m.button.button.label), keys: None, ..m.button.button.clone() };
        let bw = widgets::button_width(ui, &b, ButtonSize::Regular);
        if right - bw > x + 60.0 * s {
            action(ui, out, right - bw, cy, &b, m.expand, ButtonSize::Regular);
            right -= bw + 12.0 * s;
        }
    }
    let (ic, color, word) = merge_state(m);
    icon(out, ic, x, cy - 7.5 * s, 15.0 * s, color);
    let mx = x + 25.0 * s;
    let size = 12.5 * s;
    if right - mx <= 8.0 * s {
        return;
    }
    let ww = text_cut(ui, out, mx, cy, &word, (Font::UiBold, size, color), right - mx);
    let lx = mx + ww + ui.width(" ", Font::Ui, size);
    if right - lx > 8.0 * s {
        text_cut(ui, out, lx, cy, &m.message.join(" "), (Font::Ui, size, TEXT), right - lx);
    }
}

pub(super) fn merge(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, m: &MergeView) {
    if !m.open {
        return merge_bar(ui, out, r, m);
    }
    let (s, hair) = (ui.s, ui.hair);
    widgets::hard_shadow(out, r, 12.0 * s, s);
    framed(out, r, 12.0 * s, SURFACE_2, BORDER, hair);
    let pad = 12.0 * s;
    let x = r.x + pad;
    let inner = (r.w - 2.0 * pad).max(0.0);
    let mut y = r.y + pad;
    let n = m.methods.len();
    if n == 0
        && let Some(note) = &m.note
    {
        text_cut(ui, out, x, y + MESSAGE_LINE * s / 2.0, note, (Font::Ui, 12.5 * s, DIM), inner);
        y += (MESSAGE_LINE + 6.0) * s;
    }
    if n > 0 {
        let gap = 6.0 * s;
        let bw = ((inner - gap * (n - 1) as f32) / n as f32).max(0.0);
        for (k, mv) in m.methods.iter().enumerate() {
            let br = Rect::new(x + k as f32 * (bw + gap), y, bw, METHOD_H * s);
            let hit = Hit::GitAction(mv.action);
            let hov = m.live && mv.available && ui.hover == hit;
            // Never a mint fill: mint fills only the one primary button.
            // Chosen: the box's surface, a 1 pt mint outline and a bar at
            // its left. Merging blocked with nothing to choose for: all
            // alike, dim, taking no click.
            let chosen = m.live && mv.selected;
            let (fill, border, color) = if chosen {
                (SURFACE_2, SELECTED_BORDER, TEXT)
            } else if m.live && mv.available {
                (if hov { HOVER } else { NONE }, BORDER, TEXT_2)
            } else {
                (NONE, BORDER, DIM)
            };
            framed(out, br, 8.0 * s, fill, border, hair);
            if chosen {
                quad(out, Rect::new(br.x + 4.0 * s, br.y + 9.0 * s, widgets::SELECTION_BAR * s, br.h - 18.0 * s), 1.0 * s, MINT);
            }
            let reason = mv.reason.as_ref().filter(|_| !mv.available && m.live);
            let ccy = br.y + br.h / 2.0;
            let lcy = if reason.is_some() { ccy - 8.0 * s } else { ccy };
            // The icon and label, centred; cut when the button is narrow.
            let room = (bw - 20.0 * s - 20.0 * s).max(0.0);
            let label = ellipsize(ui, &mv.label, Font::UiMedium, 12.5 * s, room);
            let lw = ui.width(&label, Font::UiMedium, 12.5 * s).min(room);
            let lx = br.x + (bw - lw - 20.0 * s) / 2.0;
            if room > 0.0 {
                icon(out, Icon::Merge, lx, lcy - 7.0 * s, 14.0 * s, if chosen { MINT } else { color });
                text(out, lx + 20.0 * s, lcy, label, (Font::UiMedium, 12.5 * s, color), Some(room));
            }
            if let Some(why) = reason {
                let room = (bw - 20.0 * s).max(0.0);
                let shown = ellipsize(ui, why, Font::Ui, 11.5 * s, room);
                let ww = ui.width(&shown, Font::Ui, 11.5 * s).min(room);
                text(out, br.x + (bw - ww) / 2.0, ccy + 9.0 * s, shown, (Font::Ui, 11.5 * s, DIM_RAISED), Some(room));
            }
            if m.live {
                ui.hits.push((br, hit));
            }
        }
        y += (METHOD_H + 10.0) * s;
    }
    // What blocks merging, or that it is ready, over the box's whole
    // width; the button under it, at the right.
    let (ic, color, word) = merge_state(m);
    let cy0 = y + MESSAGE_LINE * s / 2.0;
    icon(out, ic, x, cy0 - 7.5 * s, 15.0 * s, color);
    let mx = x + 25.0 * s;
    let size = 12.5 * s;
    let right = r.x + r.w - pad;
    if right - mx > 8.0 * s {
        let ww = text_cut(ui, out, mx, cy0, &word, (Font::UiBold, size, color), right - mx);
        for (k, line) in m.message.iter().enumerate() {
            let lx = if k == 0 { mx + ww + ui.width(" ", Font::Ui, size) } else { mx };
            let cy = cy0 + k as f32 * MESSAGE_LINE * s;
            if right - lx > 8.0 * s && cy + MESSAGE_LINE * s / 2.0 <= r.y + r.h + 0.5 {
                text_cut(ui, out, lx, cy, line, (Font::Ui, size, TEXT), right - lx);
            }
        }
    }
    let lines = m.message.len().max(1) as f32;
    let bcy = y + (lines * MESSAGE_LINE + 8.0 + 14.0) * s;
    let shown = ButtonView { label: m.open_label.clone().unwrap_or_else(|| m.button.button.label.clone()), ..m.button.button.clone() };
    let bw = widgets::button_width(ui, &shown, ButtonSize::Regular);
    if !shown.label.is_empty() && right - bw >= x {
        action(ui, out, right - bw, bcy, &shown, m.button.action, ButtonSize::Regular);
    }
}

/// The reply being written: a card with what it is to, and the field.
pub(super) fn reply(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, rv: &ReplyView) {
    let (s, hair) = (ui.s, ui.hair);
    widgets::hard_shadow(out, r, 12.0 * s, s);
    framed(out, r, 12.0 * s, SURFACE_2, BORDER, hair);
    let pad = 12.0 * s;
    let x = r.x + pad;
    let w = (r.w - 2.0 * pad).max(0.0);
    let mut tw = w;
    if let Some(c) = &rv.cancel {
        let bw = widgets::button_width(ui, &c.button, ButtonSize::Toolbar);
        if bw + 80.0 * s < w {
            // On the title's line: one centre for both.
            action(ui, out, x + w - bw, r.y + pad + 12.0 * s, &c.button, c.action, ButtonSize::Toolbar);
            tw -= bw + 10.0 * s;
        }
    }
    text_cut(ui, out, x, r.y + pad + 12.0 * s, &rv.title, (Font::UiBold, 13.0 * s, TEXT), tw);
    let height = FieldView::height(rv.field.rows);
    let fr = Rect::new(x, r.y + pad + 24.0 * s, w, height * s);
    cards::block(ui, out, fr, &BlockView { height, card: None, kind: Block::Field(rv.field.clone()) });
}
