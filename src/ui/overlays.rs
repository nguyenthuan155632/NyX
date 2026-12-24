//! What is drawn over the panes: dividers and dimming, preview chips, the
//! search field and the glass popover.

use super::*;

/// Dividers, dimming, preview chips and web panes; a chip `clear` refuses
/// is left out. A web pane is not dimmed: its page cannot be.
pub(super) fn pane_chrome(ui: &mut Ui, st: &UiState, clear: &dyn Fn(Rect) -> bool) {
    for (i, p) in st.panes.iter().enumerate() {
        if let Some(web) = &p.web {
            webpane::draw(ui, p.rect, (web.focused, web.keys), i, &web.view, &web.extras);
        }
        if let Some(on) = p.chip
            && clear(crate::previewing::chip_rect(p.rect, ui.s, CHIP_W))
        {
            preview_chip(ui, p.rect, on, i);
        }
    }
    if st.panes.len() < 2 {
        return;
    }
    let c = pane_area(st, ui.s);
    let (right, bottom, line) = (c.x + c.w - 0.5, c.y + c.h - 0.5, white(0.10));
    for p in st.panes {
        let r = p.rect;
        if !p.focused && p.web.is_none() {
            // "Dim inactive panes": 8% darker fill under the text.
            quad(&mut ui.under, r, 0.0, rgb(0x04060C, 0.08));
        }
        if r.x + r.w < right {
            quad(&mut ui.under, Rect::new(r.x + r.w - ui.hair, r.y, ui.hair, r.h), 0.0, line);
        }
        if r.y + r.h < bottom {
            quad(&mut ui.under, Rect::new(r.x, r.y + r.h - ui.hair, r.w, ui.hair), 0.0, line);
        }
    }
}

/// Width of the preview chip's text area, in CSS px: room for "Preview"
/// and "Source" alike.
pub const CHIP_W: f32 = 66.0;

/// The chip at the top right of a pane (outer rect `pane`) whose file can
/// be previewed: "Source" while the preview shows (`on`), else "Preview".
fn preview_chip(ui: &mut Ui, pane: Rect, on: bool, i: usize) {
    let s = ui.s;
    let r = crate::previewing::chip_rect(pane, s, CHIP_W);
    if r.w < 30.0 * s {
        return;
    }
    let hov = ui.hover == Hit::PreviewChip(i);
    let (fill, border, color) = match (on, hov) {
        (true, false) => (mint(0.16), mint(0.45), MINT),
        (true, true) => (mint(0.24), mint(0.6), MINT),
        (false, false) => (rgb(0x121726, 0.82), white(0.14), CHIP),
        (false, true) => (rgb(0x1A2033, 0.9), white(0.22), BRIGHT),
    };
    framed(&mut ui.over, r, r.h / 2.0, fill, border, ui.hair);
    let text = if on { "Source" } else { "Preview" };
    let size = 11.0 * s;
    let tw = ui.width(text, Font::UiMedium, size);
    label(&mut ui.over, r.x + (r.w - tw) / 2.0, r.y + r.h / 2.0, text, (Font::UiMedium, size, color), Some(r.w));
    ui.hits.push((r, Hit::PreviewChip(i)));
}

/// Where the search field sits over a pane whose outer rect is `pane`, at
/// scale `s`.
pub fn find_field_rect(pane: Rect, s: f32) -> Rect {
    let w = (FIND_W * s).min(pane.w - 20.0 * s).max(0.0);
    Rect::new(pane.x + pane.w - 10.0 * s - w, pane.y + 10.0 * s, w, FIND_H * s)
}

/// The search field at the top right of the searched pane: magnifier, the
/// query with its caret, and the match count.
pub(super) fn find_field(ui: &mut Ui, f: &FindView) {
    let (s, hair) = (ui.s, ui.hair);
    let panel = find_field_rect(f.pane, s);
    framed(&mut ui.over, panel, 10.0 * s, rgb(0x121726, 0.88), white(0.16), hair);
    ui.hits.push((panel, Hit::Find));
    let cy = panel.y + panel.h / 2.0;
    magnifier(&mut ui.over, panel.x + 12.0 * s, cy - 8.5 * s, s);
    let mut end = panel.x + panel.w - 12.0 * s;
    if !f.count.is_empty() {
        let size = 11.5 * s;
        let cw = ui.width(&f.count, Font::UiMedium, size);
        let found = f.count.starts_with(|c: char| c.is_ascii_digit());
        let x = (end - cw).max(panel.x + 38.0 * s);
        label(&mut ui.over, x, cy, f.count.as_str(), (Font::UiMedium, size, if found { MINT } else { RED }), Some(end - x));
        end = x - 10.0 * s;
    }
    let qx = panel.x + 38.0 * s;
    let qmax = (end - qx).max(0.0);
    let qsize = 13.5 * s;
    let mut caret = qx;
    if f.query.is_empty() {
        label(&mut ui.over, qx, cy, "Find in scrollback", (Font::Ui, qsize, MUTED), Some(qmax));
    } else {
        caret += ui.width(&f.query, Font::Ui, qsize).min(qmax) + 1.0 * s;
        label(&mut ui.over, qx, cy, f.query.as_str(), (Font::Ui, qsize, BRIGHT), Some(qmax));
    }
    quad(&mut ui.over, Rect::new(caret, cy - 8.0 * s, 1.5 * s, 16.0 * s), 0.0, MINT);
}

/// Glass popover under the glass button; returns the fill and blur tracks.
pub(super) fn glass(ui: &mut Ui, st: &UiState, g: &GlassView) -> (Rect, Rect) {
    let s = ui.s;
    let w = (GLASS_W * s).min(st.width - 16.0 * s).max(0.0);
    let x = (st.width - 14.0 * s - w).max(0.0);
    let panel = Rect::new(x, TITLE_H * s + 6.0 * s, w, GLASS_H * s);
    framed(&mut ui.over, panel, 14.0 * s, rgb(0x121726, 0.88), white(0.16), ui.hair);
    ui.hits.push((panel, Hit::Glass));

    let (ix, iw) = (x + 18.0 * s, (w - 36.0 * s).max(0.0));
    let mut y = panel.y + ui.hair + 16.0 * s;
    let hsize = 12.0 * s;
    let hw = ui.width("GLASS", Font::UiMedium, hsize);
    label(&mut ui.over, ix, y + 7.5 * s, "GLASS", (Font::UiMedium, hsize, BRIGHT), None);
    let sub = (Font::Ui, 11.5 * s, MUTED);
    label(&mut ui.over, ix + hw + 8.0 * s, y + 7.5 * s, format!("{} · live", keys(Action::ToggleGlass)), sub, Some(iw - hw - 8.0 * s));
    y += 29.0 * s;

    let fill_t = (g.fill - FILL_MIN) / (1.0 - FILL_MIN);
    let fill_value = format!("{:.0}%", g.fill * 100.0);
    let fill = slider(ui, ix, iw, y, ("Fill", fill_value), fill_t, Hit::FillSlider);
    y += 47.0 * s;
    let blur_value = format!("{:.0}px", g.blur);
    let blur = slider(ui, ix, iw, y, ("Blur", blur_value), g.blur / BLUR_MAX, Hit::BlurSlider);
    y += 49.0 * s + 8.6 * s;
    let lh = 17.25 * s;
    let lines = ["Changes apply to every window right away,", "and are kept in ~/.config/nyx/config.toml."];
    for (k, line) in lines.into_iter().enumerate() {
        label(&mut ui.over, ix, y + k as f32 * lh, line, sub, Some(iw));
    }
    (fill, blur)
}

/// Label row plus a 20px slider; returns the track rect.
fn slider(ui: &mut Ui, ix: f32, iw: f32, y: f32, text: (&str, String), t: f32, hit: Hit) -> Rect {
    let s = ui.s;
    let (name, value) = text;
    let cy = y + 7.5 * s;
    label(&mut ui.over, ix, cy, name, (Font::UiMedium, 12.0 * s, LABEL), None);
    let vsize = 12.0 * s;
    let vw = ui.width(&value, Font::Mono, vsize);
    label(&mut ui.over, ix + iw - vw, cy, value, (Font::Mono, vsize, MINT), None);

    let track = Rect::new(ix, y + 17.0 * s, iw, 20.0 * s);
    let tcy = track.y + track.h / 2.0;
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { 0.0 };
    let knob_x = ix + t * iw;
    quad(&mut ui.over, Rect::new(ix, tcy - 2.0 * s, iw, 4.0 * s), 2.0 * s, white(0.14));
    quad(&mut ui.over, Rect::new(ix, tcy - 2.0 * s, knob_x - ix, 4.0 * s), 2.0 * s, MINT);
    let r = if ui.hover == hit { 8.0 * s } else { 7.0 * s };
    quad(&mut ui.over, Rect::new(knob_x - r, tcy - r, 2.0 * r, 2.0 * r), r, MINT);
    ui.hits.push((track, hit));
    track
}
