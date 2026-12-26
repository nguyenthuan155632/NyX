use super::*;

// The page ------------------------------------------------------------------

/// Draw a pull request's page in `body` (the list's rect).
pub(in crate::ui) fn draw_pull(ui: &mut Ui, out: &mut Vec<Prim>, body: Rect, v: &PullView) {
    let s = ui.s;
    let dock_h = v.dock.as_ref().map_or(0.0, |d| d.height() * s);
    // Rows stay above the dock, and in the body.
    let mut bottom = body.y + body.h;
    if v.dock.is_some() {
        bottom -= dock_h;
        if v.room > 0.0 {
            bottom = bottom.max(body.y + v.room * s).min(body.y + body.h - dock_h);
        }
    }
    // The rows scroll under the pinned strip: cut to below it.
    let pin_h = if v.pinned.is_some() { (PIN_H * s).min(body.h) } else { 0.0 };
    let lo = body.y + pin_h;
    // The rail goes on from the row before: a dot under a line or a dot
    // has the line up to it.
    let mut joined = false;
    for (y, row) in &v.rows {
        let above = std::mem::replace(&mut joined, matches!(row.rail, Rail::Line | Rail::Dot(..)));
        let (top, h) = (body.y + y * s, row.height * s);
        if top + h <= lo + 0.5 || top >= bottom - 0.5 || h <= 0.0 {
            continue;
        }
        // A row only partly above the dock or the body's top shows its part.
        let from = widgets::mark(ui, out);
        pull_row_in(ui, out, Rect::new(body.x, top, body.w, h), row, above);
        if top < lo - 0.5 || top + h > bottom + 0.5 {
            widgets::clip_band(ui, out, from, lo, bottom);
        }
    }
    if let Some(p) = &v.pinned {
        pinned(ui, out, Rect::new(body.x, body.y, body.w, pin_h), p);
    }
    if let Some(d) = &v.dock {
        let r = Rect::new(body.x, body.y + body.h - dock_h, body.w, dock_h);
        match d {
            Dock::Merge(m) => merge(ui, out, r, m),
            Dock::Reply(rv) => reply(ui, out, r, rv),
        }
    }
}

/// The strip pinned over a page scrolled past its header, in `r`:
/// surface-1 with a line under it; ← at the left, the tabs at the right,
/// "#418" and the title between (cut at its end), then the state's pill.
/// Short of room the tabs lose their counts, then the pill goes; the
/// title keeps at least a few words.
fn pinned(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, p: &PinnedView) {
    let (s, hair) = (ui.s, ui.hair);
    if r.h <= 0.0 {
        return;
    }
    quad(out, r, 0.0, SURFACE_1);
    quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, BORDER);
    // The rows under it are cut to below it, their hits too: a click on
    // the strip's ground is the panel's.
    let cy = r.y + r.h / 2.0;
    let right = r.x + r.w;
    let back = ButtonView { label: "←".into(), keys: None, icon: None, kind: ButtonKind::Ghost, ..p.back.button.clone() };
    let br = action(ui, out, r.x, cy, &back, p.back.action, ButtonSize::Toolbar);
    let x = br.x + br.w + 8.0 * s;
    let (size, count_size, gap) = (12.5 * s, 11.0 * s, 14.0 * s);
    let tab_w = |ui: &mut Ui, counts: bool| -> Vec<f32> {
        p.tabs.iter().map(|(l, n, _, _)| ui.width(l, Font::UiMedium, size) + n.filter(|_| counts).map_or(0.0, |n| 5.0 * s + ui.width(&n.to_string(), Font::Mono, count_size))).collect()
    };
    let total = |ws: &[f32]| ws.iter().sum::<f32>() + gap * ws.len().saturating_sub(1) as f32;
    let number_w = ui.width(&p.number, Font::Mono, 12.0 * s) + 6.0 * s;
    let chip_w = widgets::chip_width(ui, &p.chip) + 8.0 * s;
    // The title's least: its number and a few words.
    let least = number_w + 60.0 * s;
    let mut counts = true;
    let mut widths = tab_w(ui, true);
    if right - total(&widths) - 12.0 * s - chip_w - x < least {
        counts = false;
        widths = tab_w(ui, false);
    }
    let tabs_x = right - total(&widths);
    let with_chip = tabs_x - 12.0 * s - chip_w - x >= least;
    // The tabs, a mint bar under the chosen one.
    let mut tx = tabs_x;
    for ((label, n, selected, act), w) in p.tabs.iter().zip(&widths) {
        if tx < x {
            break;
        }
        let color = if *selected || ui.hover == Hit::GitAction(*act) { TEXT } else { DIM_RAISED };
        text(out, tx, cy, label.clone(), (Font::UiMedium, size, color), None);
        if let Some(n) = n.filter(|_| counts) {
            let lw = ui.width(label, Font::UiMedium, size);
            text(out, tx + lw + 5.0 * s, cy, n.to_string(), (Font::Mono, count_size, DIM), None);
        }
        if *selected {
            quad(out, Rect::new(tx, r.y + r.h - 2.0 * s, *w, 2.0 * s), 0.0, MINT);
        }
        ui.hits.push((Rect::new(tx - gap / 2.0, r.y, w + gap, r.h), Hit::GitAction(*act)));
        tx += w + gap;
    }
    // The number and the title, then the pill after the title.
    let end = tabs_x - 12.0 * s - if with_chip { chip_w } else { 0.0 };
    if end - x <= number_w {
        return;
    }
    text(out, x, cy, p.number.clone(), (Font::Mono, 12.0 * s, DIM), None);
    let tx = x + number_w;
    let tw = text_cut(ui, out, tx, cy, &p.title, (Font::UiMedium, 13.0 * s, TEXT), end - tx);
    if with_chip {
        chip(ui, out, tx + tw + 8.0 * s, cy, &p.chip);
    }
}

/// A comment box's body under the pointer: a shade over surface-1.
const BOX_HOVER: Rgba = crate::scene::rgb(0x252833, 1.0);

/// The rail's part on a row in `r` (the rail's column): a dot with its
/// icon centred on the row's first 36 points, or the line. The line is
/// always at the column's `RAIL_X`, so it is unbroken from dot to dot: it
/// runs behind a dot (from the row's top when the rail comes from `above`),
/// the dot opaque over it.
fn rail(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, rail: Rail, above: bool) {
    let (s, hair) = (ui.s, ui.hair);
    let x = r.x + RAIL_X * s - hair / 2.0;
    match rail {
        Rail::None | Rail::Blank => {}
        Rail::Dot(i, t) => {
            let d = 24.0 * s;
            let dy = r.y + ((r.h.min(36.0 * s) - d) / 2.0).max(0.0);
            let from = if above { r.y } else { dy + d / 2.0 };
            if r.y + r.h > from {
                quad(out, Rect::new(x, from, hair, r.y + r.h - from), 0.0, BORDER);
            }
            let dx = r.x + RAIL_X * s - d / 2.0;
            framed(out, Rect::new(dx, dy, d, d), d / 2.0, SURFACE_1, BORDER, hair);
            icon(out, i, dx + 5.5 * s, dy + 5.5 * s, 13.0 * s, tone(t));
        }
        Rail::Line => quad(out, Rect::new(x, r.y, hair, r.h), 0.0, BORDER),
    }
}

/// The stop of the page the pointer is on: a stop's row (`GitAction`
/// from `pull::ITEM`) or a control of one (`GitItem`, `pull::item_code`).
fn hovered_stop(h: Hit) -> Option<usize> {
    use crate::gitpanel::pull::{ITEM, PICK_CODE};
    match h {
        Hit::GitAction(a) if (ITEM..u8::MAX).contains(&a) => Some((a - ITEM) as usize),
        Hit::GitItem(c) if c < PICK_CODE => ((c >> 8) as usize).checked_sub(1),
        _ => None,
    }
}

/// Row `row` of the page in `full`: the rail's column, its card's part
/// (or its comment box's), then the row in it.
fn pull_row_in(ui: &mut Ui, out: &mut Vec<Prim>, full: Rect, row: &PullRow, above: bool) {
    let (s, hair) = (ui.s, ui.hair);
    let mut r = full;
    if row.rail != Rail::None {
        rail(ui, out, r, row.rail, above);
        let w = (RAIL_W * s).min(r.w);
        r = Rect::new(r.x + w, r.y, r.w - w, r.h);
    }
    let boxed = row.card.is_some() && row.fill != Fill::Card;
    if let Some(part) = row.card {
        let hov = row.hit.is_some_and(|h| ui.hover == Hit::GitAction(h));
        let (fill, radius) = match row.fill {
            Fill::Card => (SURFACE_2, 12.0),
            Fill::Box if hov => (BOX_HOVER, 8.0),
            Fill::Box => (SURFACE_1, 8.0),
            Fill::Strip => (SURFACE_2, 8.0),
        };
        // The pointer anywhere on a box (a control of it too) lights its
        // whole border.
        let lit = boxed && row.outer.is_some_and(|(a, b)| hovered_stop(ui.hover).is_some_and(|k| (a..=b).contains(&k)));
        let border = if lit { widgets::BORDER_HOVER } else { BORDER };
        widgets::card_part_lined(ui, out, r, part, (radius * s, fill, border));
        if row.fill == Fill::Strip && !part.bottom() {
            quad(out, Rect::new(r.x, r.y + r.h - hair, r.w, hair), 0.0, border);
        }
        // A selected comment: a bar down its box's left, in its rows.
        if boxed && row.selected {
            let rad = 8.0 * s;
            let top = if matches!(part, CardPart::Top | CardPart::Whole) { rad } else { 0.0 };
            let bottom = if part.bottom() { rad } else { 0.0 };
            quad(out, Rect::new(r.x + hair, r.y + top, 2.0 * s, (r.h - top - bottom).max(0.0)), 0.0, MINT);
        }
        r = Rect::new(r.x + CARD_PAD * s, r.y, (r.w - 2.0 * CARD_PAD * s).max(0.0), r.h);
    }
    let indent = (row.indent * s).min(r.w);
    r = Rect::new(r.x + indent, r.y, r.w - indent, r.h);
    pull_row(ui, out, r, row, boxed);
}

/// One row of the page in `r` (rail, indent and card padding taken off);
/// `boxed` when its box shows its selection and hover.
fn pull_row(ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, row: &PullRow, boxed: bool) {
    let (s, hair) = (ui.s, ui.hair);
    let hit = row.hit.map(Hit::GitAction);
    let hov = hit.is_some_and(|h| ui.hover == h);
    if !boxed {
        widgets::row_fill(ui, out, r, row.selected, hov, row.card.is_some());
    }
    // The row's hit goes first, so buttons on it take their own clicks.
    if let Some(h) = hit {
        ui.hits.push((r, h));
    }
    // A group of checks, a check, and a place or a reviewer of a finding
    // select as rows: what starts them (the ▸ / ▾, the icon) keeps clear of
    // the selection's bar.
    let c = if !boxed && hit.is_some() && matches!(row.kind, PullKind::Heading { .. } | PullKind::Check { .. } | PullKind::Place { .. } | PullKind::State { .. }) {
        let inset = (widgets::SELECTION_BAR + 6.0) * s;
        Rect::new(r.x + inset, r.y, (r.w - inset).max(0.0), r.h)
    } else {
        r
    };
    let cy = c.y + c.h / 2.0;
    let right = c.x + c.w;
    match &row.kind {
        PullKind::Space => {}
        PullKind::Top { back, buttons } => {
            let (b, bs) = top_fit(ui, c.w, ButtonView { kind: ButtonKind::Ghost, ..back.button.clone() }, buttons);
            let br = action(ui, out, c.x, cy, &b, back.action, ButtonSize::Regular);
            let mut x = right;
            for a in bs.iter().rev() {
                let w = widgets::button_width(ui, &a.button, ButtonSize::Regular);
                if x - w < br.x + br.w + 8.0 * s {
                    break;
                }
                x -= w;
                action(ui, out, x, cy, &a.button, a.action, ButtonSize::Regular);
                x -= 8.0 * s;
            }
        }
        PullKind::Title { text: t, number } => {
            let nw = number.as_ref().map_or(0.0, |n| ui.width(n, Font::Mono, 15.0 * s) + 8.0 * s);
            let tw = text_cut(ui, out, c.x, cy, t, (Font::UiBold, 18.0 * s, TEXT), (c.w - nw).max(0.0));
            if let Some(n) = number
                && c.x + tw + nw <= right + 0.01
            {
                text(out, c.x + tw + 8.0 * s, cy, n.clone(), (Font::Mono, 15.0 * s, DIM), None);
            }
        }
        PullKind::State { chip: ch, avatar, text: t } => {
            let mut at = c.x;
            let cw = chip_width(ui, ch);
            if at + cw <= right {
                chip(ui, out, at, cy, ch);
                at += cw + 8.0 * s;
            }
            if at + 16.0 * s <= right {
                at += widgets::avatar(ui, out, at, cy, avatar) + 8.0 * s;
            }
            // The base and the head as branch chips, the words between.
            // The words keep their room; the chips share what is left,
            // each as wide as it needs up to an even share, so the head is
            // never starved by the base before it.
            let words: f32 = t.iter().filter(|sp| !sp.mono).map(|sp| ui.width(&sp.text, Font::Ui, 12.5 * s)).sum();
            let natural: Vec<f32> = t.iter().filter(|sp| sp.mono).map(|sp| widgets::branch_chip_width(ui, &sp.text)).collect();
            let free = (right - at - words - natural.len() as f32 * 6.0 * s).max(0.0);
            let shares = fair_shares(&natural, free);
            let mut chips = shares.into_iter();
            for sp in t {
                if right - at <= 4.0 * s {
                    break;
                }
                if sp.mono {
                    let room = chips.next().unwrap_or(0.0).min(right - at - 4.0 * s);
                    at += widgets::branch_chip(ui, out, at + 2.0 * s, cy, &sp.text, room) + 6.0 * s;
                } else {
                    at += text_cut(ui, out, at, cy, &sp.text, (Font::Ui, 12.5 * s, tone(sp.tone)), right - at);
                }
            }
        }
        PullKind::Tabs(tabs) => tab_row(ui, out, c, tabs),
        PullKind::Text { spans: sps, size, bold } => text_line(ui, out, c.x, cy, right, sps, (*size, *bold)),
        PullKind::Rich { line, focus } => super::rich::draw_line(ui, out, c, line, *focus),
        PullKind::Heading { title, note } => {
            let tw = text_cut(ui, out, c.x, cy, title, (Font::UiBold, 13.0 * s, TEXT), c.w);
            let at = c.x + tw + 8.0 * s;
            if right - at > 8.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.0 * s, DIM), right - at);
            }
        }
        PullKind::Check { icon: i, tone: t, name, required, word, note, details, controls: ctl } => {
            let color = tone(*t);
            icon(out, *i, c.x, cy - 7.5 * s, 15.0 * s, color);
            let mut end = right;
            // Details ↩ (the row's own click) only on the check selected or
            // under the pointer, as its Log and Re-run.
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            let shows = row.selected || hov || over;
            // The name keeps its first 24 characters (or all of it): the
            // buttons give up their keycaps for it first.
            let pw = if *required { widgets::pill_width(ui, "Required") + widgets::PILL_AFTER * s } else { 0.0 };
            let ww = ui.width(word, Font::UiMedium, 12.5 * s);
            let first: String = name.chars().take(24).collect();
            let need = 23.0 * s + ui.width(&first, Font::UiMedium, 13.0 * s) + 8.0 * s + pw + if word.is_empty() { 0.0 } else { ww + 8.0 * s };
            let mut details_b = ButtonView { label: "Details".into(), kind: ButtonKind::Ghost, keys: Some("↩".into()), ..ButtonView::default() };
            let mut ctl: Vec<ItemControl> = ctl.clone();
            if shows {
                let dw = if *details { widgets::button_width(ui, &details_b, ButtonSize::Toolbar) + 8.0 * s } else { 0.0 };
                let cw = if ctl.is_empty() { 0.0 } else { controls_width(ui, &ctl) + 8.0 * s };
                if c.w - dw - cw < need {
                    details_b.keys = None;
                    for x in &mut ctl {
                        if let ItemControl::Button { button, .. } = x {
                            button.keys = None;
                        }
                    }
                }
            }
            let ctl = &ctl;
            if *details && shows {
                let b = details_b;
                let w = widgets::button_width(ui, &b, ButtonSize::Toolbar);
                if end - w > c.x + 80.0 * s {
                    // The row's hit is the button's too.
                    widgets::button(ui, out, end - w, cy, &b, ButtonSize::Toolbar, hov);
                    end -= w + 8.0 * s;
                }
            }
            // Log and Re-run, inline, only on the check selected or under
            // the pointer: the list stays one line a check.
            if !ctl.is_empty() && shows {
                let w = controls_width(ui, ctl);
                let x0 = (end - w).max(c.x + 140.0 * s);
                if x0 < end {
                    controls(ui, out, Rect::new(x0, c.y, end - x0, c.h), &[], ctl);
                    end = x0 - 8.0 * s;
                }
            }
            let mut at = c.x + 23.0 * s;
            let room = (end - at - pw - if word.is_empty() { 0.0 } else { ww + 8.0 * s }).max(0.0);
            at += text_cut(ui, out, at, cy, name, (Font::UiMedium, 13.0 * s, TEXT), room) + 8.0 * s;
            if *required && at + pw <= end + 0.5 {
                at += widgets::pill(ui, out, at, cy, "Required", Tone::Amber) + widgets::PILL_AFTER * s;
            }
            // The state's word whole, never cut (the name is, for it); the
            // note (how long it ran, why) where there is room for some of it.
            if !word.is_empty() && end - at >= ww - 0.5 {
                text(out, at, cy, word.clone(), (Font::UiMedium, 12.5 * s, color), None);
                at += ww + 8.0 * s;
            }
            if !note.is_empty() && end - at > 40.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.0 * s, DIM), end - at);
            }
        }
        PullKind::Field { label, items, controls: ctl } => {
            // Its controls at the right while it is selected or under the
            // pointer (or one of them is), the items cut to the room left.
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            let mut end = right;
            if !ctl.is_empty() && (row.selected || hov || over) {
                let w = controls_width(ui, ctl);
                let x0 = (right - w).max(c.x + (FIELD_COL * s).min(c.w));
                controls(ui, out, Rect::new(x0, c.y, right - x0, c.h), &[], ctl);
                end = x0 - 8.0 * s;
            }
            field_row(ui, out, Rect::new(c.x, c.y, (end - c.x).max(0.0), c.h), label.as_deref(), items);
        }
        PullKind::Event { avatar, text: t, age, controls: ctl } => {
            let mut at = c.x;
            if let Some(a) = avatar
                && at + 16.0 * s <= right
            {
                at += widgets::avatar(ui, out, at, cy, a) + 8.0 * s;
            }
            let mut end = right;
            if !age.is_empty() {
                let w = ui.width(age, Font::Ui, 12.0 * s);
                if end - w > at {
                    text(out, end - w, cy, age.clone(), (Font::Ui, 12.0 * s, DIM), None);
                    end -= w + 10.0 * s;
                }
            }
            // Quote reply, Edit, Delete: on the comment selected or under
            // the pointer only, left of its age.
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            if !ctl.is_empty() && (row.selected || hov || over) {
                let w = controls_width(ui, ctl);
                let x0 = (end - w).max(at + 120.0 * s);
                if x0 < end {
                    controls(ui, out, Rect::new(x0, c.y, end - x0, c.h), &[], ctl);
                    end = x0 - 8.0 * s;
                }
            }
            // With an avatar the first span is the author's name: bold.
            match t.split_first() {
                Some((first, rest)) if avatar.is_some() && end - at > 4.0 * s => {
                    let room = end - at;
                    at += text_cut(ui, out, at, cy, &first.text, (Font::UiBold, 12.5 * s, tone(first.tone)), room);
                    spans(ui, out, at, cy, end, rest, (12.5 * s, Font::Ui));
                }
                _ => {
                    spans(ui, out, at, cy, end, t, (12.5 * s, Font::Ui));
                }
            }
        }
        PullKind::Commit { sha, subject, age, avatar, ci } => {
            let mut x = c.x;
            if let Some(a) = avatar
                && c.w > 120.0 * s
            {
                x += widgets::avatar(ui, out, x, cy, a) + 8.0 * s;
            }
            let sw = text_cut(ui, out, x, cy, sha, (Font::Mono, 12.0 * s, DIM), (right - x).max(0.0));
            let at = x + sw + 10.0 * s;
            let mut end = right;
            if let Some(a) = age {
                let w = ui.width(a, Font::Ui, 12.0 * s);
                if end - w > at {
                    text(out, end - w, cy, a.clone(), (Font::Ui, 12.0 * s, DIM), None);
                    end -= w + 10.0 * s;
                }
            }
            if let Some(t) = ci {
                let mark = match t {
                    Tone::Mint => "✓",
                    Tone::Danger => "✗",
                    _ => "●",
                };
                let w = ui.width(mark, Font::UiMedium, 12.0 * s);
                if end - w > at + 40.0 * s {
                    text(out, end - w, cy, mark, (Font::UiMedium, 12.0 * s, tone(*t)), None);
                    end -= w + 10.0 * s;
                }
            }
            if end - at > 8.0 * s {
                text_cut(ui, out, at, cy, subject, (Font::Ui, 12.5 * s, TEXT), end - at);
            }
        }
        PullKind::Place { path, line, chips, folded, note, controls: ctl } => {
            let mut end = right;
            let over = ctl.iter().any(|x| matches!(x, ItemControl::Button { hit, .. } | ItemControl::React { hit } if ui.hover == Hit::GitItem(*hit)));
            if !ctl.is_empty() && (row.selected || hov || over) {
                let w = controls_width(ui, ctl);
                let x0 = (end - w).max(c.x + 140.0 * s);
                if x0 < end {
                    controls(ui, out, Rect::new(x0, c.y, end - x0, c.h), &[], ctl);
                    end = x0 - 8.0 * s;
                }
            }
            let mut x = c.x;
            if *folded {
                text(out, x, cy, "▸", (Font::Ui, 12.0 * s, DIM), None);
                x += 14.0 * s;
            }
            let lw = if line.is_empty() { 0.0 } else { ui.width(line, Font::Mono, 12.0 * s) };
            let widths: Vec<f32> = chips.iter().map(|ch| widgets::pill_width(ui, &ch.text)).collect();
            let cw = widths.iter().map(|w| w + widgets::PILL_AFTER * s).sum::<f32>();
            // A folded thread's note ("2 comments · Ada") is kept whole: the
            // path is cut in its middle for it first.
            let nw = if note.is_empty() { 0.0 } else { ui.width(note, Font::Ui, 12.0 * s) + 8.0 * s };
            // The path keeps at least a few characters, before the pills do;
            // it is cut in its middle, its file name kept.
            let room = (end - x - lw - cw - nw - 8.0 * s).max((end - x - lw - nw).min(120.0 * s)).max((end - x - lw - nw).min(60.0 * s)).max(0.0);
            // Never less than its file name (up to 120 points) while the
            // row has that: the note gives way first, the folders are cut.
            let file = path.rsplit('/').next().unwrap_or(path);
            let least = (ui.width(&format!("…/{file}"), Font::Mono, 12.0 * s)).min(120.0 * s).min((end - x - lw).max(0.0));
            let room = room.max(least);
            let mut at = x + text_cut_middle(ui, out, x, cy, path, (Font::Mono, 12.0 * s, TEXT_2), room);
            if lw > 0.0 && at + lw <= end + 0.01 {
                text(out, at, cy, line.clone(), (Font::Mono, 12.0 * s, DIM), None);
                at += lw;
            }
            at += 8.0 * s;
            for (ch, w) in chips.iter().zip(widths) {
                if at + w + nw > end + 0.01 {
                    break;
                }
                at += widgets::pill(ui, out, at, cy, &ch.text, ch.tone) + widgets::PILL_AFTER * s;
            }
            if !note.is_empty() && end - at > 24.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.0 * s, DIM), end - at);
            }
        }
        PullKind::Code { number, numbered, text: t, kind, lit, first, last } => {
            let fill = match kind {
                Kind::Context if *lit => widgets::AMBER_FILL,
                Kind::Context => WINDOW,
                Kind::Added => ADDED,
                Kind::Removed => REMOVED,
            };
            let part = match (first, last) {
                (true, true) => CardPart::Whole,
                (true, false) => CardPart::Top,
                (false, true) => CardPart::Bottom,
                (false, false) => CardPart::Middle,
            };
            widgets::card_part(ui, out, c, part, 8.0 * s, fill);
            let dim = if *kind == Kind::Context { DIM } else { DIM_RAISED };
            let size = 12.0 * s;
            let col = if *numbered { 36.0 * s } else { 6.0 * s };
            if !number.is_empty() {
                let nw = ui.width(number, Font::Mono, size).min(col - 4.0 * s);
                text_cut(ui, out, c.x + col - 6.0 * s - nw, cy, number, (Font::Mono, size, dim), nw.max(0.0));
            }
            let at = c.x + col + 6.0 * s;
            if right - 8.0 * s - at > 4.0 * s {
                text_cut(ui, out, at, cy, t, (Font::Mono, size, TEXT), right - 8.0 * s - at);
            }
        }
        PullKind::File { letter, tone: t, path, added, removed } => {
            let color = tone(*t);
            let side = 16.0 * s;
            framed(out, Rect::new(c.x, cy - side / 2.0, side, side), 4.0 * s, NONE, color, hair);
            let lw = ui.width(letter, Font::MonoBold, 11.0 * s);
            text(out, c.x + (side - lw) / 2.0, cy, letter.clone(), (Font::MonoBold, 11.0 * s, color), None);
            let at = c.x + 24.0 * s;
            let cw = widgets::draw_counts(ui, out, right, cy, *added, *removed);
            let room = right - cw - 10.0 * s - at;
            if room > 8.0 * s {
                // The folder dim, the name bright; cut in the middle.
                let shown = widgets::cut_middle(ui, path, Font::Mono, 12.5 * s, room);
                let (dir, name) = match shown.rfind('/') {
                    Some(i) => shown.split_at(i + 1),
                    None => ("", shown.as_str()),
                };
                let mut x = at;
                if !dir.is_empty() {
                    text(out, x, cy, dir.to_string(), (Font::Mono, 12.5 * s, DIM), None);
                    x += ui.width(dir, Font::Mono, 12.5 * s);
                }
                text(out, x, cy, name.to_string(), (Font::Mono, 12.5 * s, TEXT), None);
            }
        }
        PullKind::Note { icon: i, tone: t, text: note, buttons } => {
            icon(out, *i, c.x, cy - 7.0 * s, 14.0 * s, tone(*t));
            let at = c.x + 22.0 * s;
            let mut end = right;
            for b in buttons.iter().rev() {
                let size = if c.h >= 28.0 * s { ButtonSize::Regular } else { ButtonSize::Toolbar };
                let w = widgets::button_width(ui, &b.button, size);
                if end - w > at + 40.0 * s {
                    action(ui, out, end - w, cy, &b.button, b.action, size);
                    end -= w + 10.0 * s;
                }
            }
            if end - at > 8.0 * s {
                text_cut(ui, out, at, cy, note, (Font::Ui, 12.5 * s, TEXT_2), end - at);
            }
        }
        PullKind::Controls { left, right } => {
            // The add-reaction button shows on the comment selected or under
            // the pointer, or where it has reactions already; its room stays,
            // so nothing moves when it shows.
            let reacted = left.iter().any(|x| matches!(x, ItemControl::Reaction { .. }));
            let here = row.selected || row.outer.is_some_and(|(a, b)| hovered_stop(ui.hover).is_some_and(|k| (a..=b).contains(&k)));
            if reacted || here || !left.iter().any(|x| matches!(x, ItemControl::React { .. })) {
                controls(ui, out, c, left, right);
            } else {
                let left: Vec<ItemControl> = left.iter().filter(|x| !matches!(x, ItemControl::React { .. })).cloned().collect();
                controls(ui, out, c, &left, right);
            }
        }
    }
}
