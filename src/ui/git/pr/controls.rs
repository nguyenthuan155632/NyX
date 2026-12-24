use super::*;

/// The page's header made to fit `w`: the back button and the buttons as
/// they are, or, short of room, in this order of sacrifice: the keycaps,
/// then the labels of buttons that have an icon (GitHub becomes its
/// icon), then the buttons between the first (Review) and the last (⋯),
/// the first of them first (Checkout, which ⋯ has too), then the back
/// button's words. The first and the last are never left out.
pub(super) fn top_fit(ui: &mut Ui, w: f32, back: ButtonView, buttons: &[ActionView]) -> (ButtonView, Vec<ActionView>) {
    let s = ui.s;
    let width = |ui: &mut Ui, back: &ButtonView, bs: &[ActionView]| {
        widgets::button_width(ui, back, ButtonSize::Regular) + bs.iter().map(|a| widgets::button_width(ui, &a.button, ButtonSize::Regular) + 8.0 * s).sum::<f32>()
    };
    let mut back = back;
    let mut bs: Vec<ActionView> = buttons.to_vec();
    if width(ui, &back, &bs) <= w {
        return (back, bs);
    }
    back.keys = None;
    for a in &mut bs {
        a.button.keys = None;
    }
    if width(ui, &back, &bs) <= w {
        return (back, bs);
    }
    for a in &mut bs {
        if a.button.icon.is_some() {
            a.button.label.clear();
        }
    }
    while width(ui, &back, &bs) > w && bs.len() > 2 {
        bs.remove(1);
    }
    if width(ui, &back, &bs) > w {
        back.label = "←".into();
    }
    (back, bs)
}

/// Width of a reaction's pill: the emoji, then its count when it has one.
pub(super) fn pill_width(ui: &mut Ui, emoji: &str, count: u32, key: Option<&str>) -> f32 {
    let s = ui.s;
    let mut w = 8.0 * s + ui.width(emoji, Font::Ui, 13.0 * s) + 8.0 * s;
    if count > 0 {
        w += 5.0 * s + ui.width(&count.to_string(), Font::Mono, 11.5 * s);
    }
    if let Some(k) = key {
        w += 5.0 * s + widgets::keycap_width(ui, k);
    }
    w
}

/// Size of the add-reaction button.
const REACT_W: f32 = 24.0;
const REACT_H: f32 = 20.0;

/// Width of buttons `ctl` side by side, as `controls` draws them on the
/// right.
pub(super) fn controls_width(ui: &mut Ui, ctl: &[ItemControl]) -> f32 {
    let s = ui.s;
    let ws: Vec<f32> = ctl
        .iter()
        .filter_map(|x| match x {
            ItemControl::Button { button, .. } => Some(widgets::button_width(ui, button, ButtonSize::Toolbar)),
            ItemControl::React { .. } => Some(REACT_W * s),
            _ => None,
        })
        .collect();
    ws.iter().sum::<f32>() + 6.0 * s * ws.len().saturating_sub(1) as f32
}

/// The add-reaction button at `x`: ☺ in a 24×20 outline; its rect.
fn react_button(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, hit: u32) -> Rect {
    let (s, hair) = (ui.s, ui.hair);
    let h = Hit::GitItem(hit);
    let r = Rect::new(x, cy - REACT_H * s / 2.0, REACT_W * s, REACT_H * s);
    framed(out, r, 6.0 * s, if ui.hover == h { HOVER } else { NONE }, BORDER, hair);
    let w = ui.width("☺", Font::Ui, 13.0 * s);
    text(out, x + (r.w - w) / 2.0, cy, "☺", (Font::Ui, 13.0 * s, DIM_RAISED), None);
    ui.hits.push((r, h));
    r
}

/// The controls of a comment or a thread in `r`: reactions from the left,
/// buttons from the right; what does not fit is left out, the buttons
/// first kept.
pub(super) fn controls(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, left: &[ItemControl], right: &[ItemControl]) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    let mut end = r.x + r.w;
    for c in right.iter().rev() {
        match c {
            ItemControl::Button { button, hit } => {
                let w = widgets::button_width(ui, button, ButtonSize::Toolbar);
                if end - w < r.x {
                    break;
                }
                end -= w;
                let h = Hit::GitItem(*hit);
                let hov = ui.hover == h;
                let br = widgets::button(ui, out, end, cy, button, ButtonSize::Toolbar, hov);
                if !button.disabled {
                    ui.hits.push((br, h));
                }
            }
            ItemControl::React { hit } => {
                if end - REACT_W * s < r.x {
                    break;
                }
                end -= REACT_W * s;
                react_button(ui, out, end, cy, *hit);
            }
            _ => continue,
        }
        end -= 6.0 * s;
    }
    let mut at = r.x;
    for c in left {
        match c {
            ItemControl::React { hit } => {
                if at + REACT_W * s > end - 4.0 * s {
                    break;
                }
                react_button(ui, out, at, cy, *hit);
                at += (REACT_W + 6.0) * s;
            }
            ItemControl::Reaction { emoji, count, mine, hit, key } => {
                let w = pill_width(ui, emoji, *count, key.as_deref());
                if at + w > end - 4.0 * s {
                    break;
                }
                let h = Hit::GitItem(*hit);
                let hov = ui.hover == h;
                let pr = Rect::new(at, cy - PILL_H * s / 2.0, w, PILL_H * s);
                let (fill, border) = if *mine {
                    (SELECTED, SELECTED_BORDER)
                } else {
                    (if hov { HOVER } else { NONE }, BORDER)
                };
                framed(out, pr, PILL_H * s / 2.0, fill, border, hair);
                let mut x = at + 8.0 * s;
                text(out, x, cy, emoji.clone(), (Font::Ui, 13.0 * s, TEXT), None);
                x += ui.width(emoji, Font::Ui, 13.0 * s) + 5.0 * s;
                if *count > 0 {
                    let t = count.to_string();
                    text(out, x, cy, t.clone(), (Font::Mono, 11.5 * s, if *mine { MINT } else { TEXT_2 }), None);
                    x += ui.width(&t, Font::Mono, 11.5 * s) + 5.0 * s;
                }
                if let Some(k) = key {
                    widgets::keycap(ui, out, x, cy, k, DIM);
                }
                ui.hits.push((pr, h));
                at += w + 6.0 * s;
            }
            ItemControl::Button { button, hit } => {
                let w = widgets::button_width(ui, button, ButtonSize::Toolbar);
                if at + w > end - 4.0 * s {
                    break;
                }
                let h = Hit::GitItem(*hit);
                let hov = ui.hover == h;
                let br = widgets::button(ui, out, at, cy, button, ButtonSize::Toolbar, hov);
                ui.hits.push((br, h));
                at += w + 6.0 * s;
            }
        }
    }
}

/// The tabs: label and count each, a mint bar under the selected one, a
/// line under them all, and "[ ] tabs" at the right while it fits.
pub(super) fn tab_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, tabs: &[(String, Option<u32>, bool, u8)]) {
    let (s, hair) = (ui.s, ui.hair);
    let bottom = r.y + r.h;
    quad(out, Rect::new(r.x, bottom - hair, r.w, hair), 0.0, BORDER);
    let cy = r.y + r.h / 2.0 - 1.0 * s;
    let right = r.x + r.w;
    let widths: Vec<f32> = tabs
        .iter()
        .map(|(label, count, _, _)| ui.width(label, Font::UiMedium, 13.0 * s) + count.map_or(0.0, |n| 6.0 * s + ui.width(&n.to_string(), Font::Mono, 11.0 * s)))
        .collect();
    let total = widths.iter().sum::<f32>() + 20.0 * s * widths.len().saturating_sub(1) as f32;
    let keys = ["[".to_string(), "]".to_string()];
    let hint_w = widgets::keycaps_width(ui, &keys) + 6.0 * s + ui.width("tabs", Font::Ui, 12.0 * s);
    if total + 20.0 * s + hint_w <= r.w {
        let x = right - hint_w;
        let at = x + widgets::keycaps(ui, out, x, cy, &keys, DIM) + 6.0 * s;
        text(out, at, cy, "tabs", (Font::Ui, 12.0 * s, DIM), None);
    }
    let mut x = r.x;
    for ((label, count, selected, act), w) in tabs.iter().zip(widths) {
        if x + w > right + 0.01 {
            break;
        }
        // A tab under the pointer is lit as the chosen one's text is.
        let color = if *selected || ui.hover == Hit::GitAction(*act) { TEXT } else { DIM_RAISED };
        text(out, x, cy, label.clone(), (Font::UiMedium, 13.0 * s, color), None);
        if let Some(n) = count {
            let lw = ui.width(label, Font::UiMedium, 13.0 * s);
            text(out, x + lw + 6.0 * s, cy, n.to_string(), (Font::Mono, 11.0 * s, DIM), None);
        }
        if *selected {
            quad(out, Rect::new(x, bottom - 2.0 * s, w, 2.0 * s), 0.0, MINT);
        }
        ui.hits.push((Rect::new(x, r.y, w, r.h), Hit::GitAction(*act)));
        x += w + 20.0 * s;
    }
}

/// A line of text laid out by the screen: plain spans in the UI font,
/// mono ones as inline code on a dark ground, cut at `right`.
pub(in crate::ui) fn text_line(ui: &mut Ui, out: &mut Vec<Prim>, x: f32, cy: f32, right: f32, sps: &[Span], (size, bold): (f32, bool)) {
    let s = ui.s;
    let plain = if bold { Font::UiBold } else { Font::Ui };
    let mut at = x;
    for sp in sps {
        let room = right - at;
        if room <= 4.0 * s {
            break;
        }
        if sp.mono {
            // Inline code: the mono font a little smaller, on a light
            // surface-2 chip no taller than the line.
            let size = size * widgets::CODE_EM * s;
            let pad = widgets::CODE_PAD_X * s;
            if room <= 2.0 * pad + 4.0 * s {
                break;
            }
            let shown = ellipsize(ui, &sp.text, Font::Mono, size, room - 2.0 * pad);
            let w = ui.width(&shown, Font::Mono, size).min(room - 2.0 * pad);
            let h = widgets::code_chip_h(size, s);
            quad(out, Rect::new(at, cy - h / 2.0, w + 2.0 * pad, h), widgets::CODE_RADIUS * s, SURFACE_2);
            text(out, at + pad, cy, shown, (Font::Mono, size, tone(sp.tone)), Some(room - 2.0 * pad));
            at += w + 2.0 * pad;
        } else {
            at += text_cut(ui, out, at, cy, &sp.text, (plain, size * s, tone(sp.tone)), room);
        }
    }
}

/// The width (points) of a card's label column ("Reviewers", "Labels").
pub(super) const FIELD_COL: f32 = 72.0;

/// A labelled line of a card: the label's column, then people and labels.
/// A person short of room loses their state's word, then the end of their
/// name.
pub(super) fn field_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, label: Option<&str>, items: &[FieldItem]) {
    let (s, hair) = (ui.s, ui.hair);
    let cy = r.y + r.h / 2.0;
    let right = r.x + r.w;
    let col = (FIELD_COL * s).min(r.w);
    if let Some(l) = label {
        text_cut(ui, out, r.x, cy, l, (Font::Ui, 12.0 * s, DIM), col - 8.0 * s);
    }
    let mut at = r.x + col;
    for (k, item) in items.iter().enumerate() {
        if k > 0 {
            at += 16.0 * s;
        }
        match item {
            FieldItem::Person { name, icon: i, tone: t, word } => {
                let nw = ui.width(name, Font::Ui, 12.5 * s);
                let ww = if word.is_empty() { 0.0 } else { 6.0 * s + 14.0 * s + 4.0 * s + ui.width(word, Font::Ui, 12.0 * s) };
                if at + 16.0 * s + 6.0 * s + nw.min(24.0 * s) > right + 0.01 {
                    break;
                }
                let whole = at + 16.0 * s + 6.0 * s + nw + ww <= right + 0.01;
                at += widgets::avatar(ui, out, at, cy, name) + 6.0 * s;
                at += text_cut(ui, out, at, cy, name, (Font::Ui, 12.5 * s, TEXT_2), right - at);
                if whole && !word.is_empty() {
                    let color = tone(*t);
                    icon(out, *i, at + 6.0 * s, cy - 7.0 * s, 14.0 * s, color);
                    text(out, at + 24.0 * s, cy, word.clone(), (Font::Ui, 12.0 * s, color), None);
                    at += ww;
                }
            }
            FieldItem::Label { name, tone: t } => {
                let tw = ui.width(name, Font::UiMedium, 11.0 * s);
                let w = tw + 18.0 * s;
                if at + w > right + 0.01 {
                    break;
                }
                let color = tone(*t);
                let mut border = color;
                border[3] *= 0.55;
                let h = 20.0 * s;
                framed(out, Rect::new(at, cy - h / 2.0, w, h), h / 2.0, NONE, border, hair);
                text(out, at + 9.0 * s, cy, name.clone(), (Font::UiMedium, 11.0 * s, color), None);
                at += w;
            }
        }
    }
}
