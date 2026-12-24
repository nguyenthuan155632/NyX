use super::*;

// Buttons -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) enum Look {
    /// Filled, with its text's colour: Take over, Hand back.
    Solid(Rgba, Rgba),
    /// Outlined in its text's colour: the answers of a prompt.
    Outline(Rgba),
    /// The one thing to do on an error page.
    Soft,
}

#[derive(Clone, Copy)]
pub(in crate::ui) struct Button {
    pub(in crate::ui) glyph: Option<Glyph>,
    /// Empty when only the glyph and the keys show.
    pub(in crate::ui) label: &'static str,
    pub(in crate::ui) keys: &'static str,
    pub(in crate::ui) look: Look,
    pub(in crate::ui) hit: fn(usize) -> Hit,
}

impl Button {
    /// Space left and right of what is in it.
    fn pads(&self) -> (f32, f32) {
        match self.look {
            _ if self.label.is_empty() => (7.0, 6.0),
            Look::Solid(..) => (11.0, 8.0),
            Look::Outline(_) => (11.0, 7.0),
            Look::Soft => (10.0, 10.0),
        }
    }

    fn keys_width(&self, ui: &mut Ui) -> f32 {
        match self.look {
            Look::Solid(..) => ui.width(self.keys, Font::MonoBold, 11.0 * ui.s) + 12.0 * ui.s,
            _ => keycap_width(ui, self.keys),
        }
    }

    pub(in crate::ui) fn width(&self, ui: &mut Ui) -> f32 {
        let s = ui.s;
        let (a, b) = self.pads();
        let glyph = if self.glyph.is_some() { 22.0 * s } else { 0.0 };
        let label = if self.label.is_empty() { 0.0 } else { ui.width(self.label, Font::UiMedium, 13.0 * s) + 8.0 * s };
        (a + b) * s + glyph + label + self.keys_width(ui)
    }

    /// Draws the button in `r` and registers it. Narrower than `width` it
    /// loses its keys, then the end of its label. `keys`: they work now.
    pub(in crate::ui) fn draw(&self, ui: &mut Ui, out: &mut Vec<Prim>, r: Rect, index: usize, keys: bool) {
        let s = ui.s;
        let hit = (self.hit)(index);
        let hover = ui.hover == hit;
        let (fill, border, ink) = match self.look {
            Look::Solid(fill, ink) => (fill, NONE, ink),
            Look::Outline(ink) => (if hover { HOVER } else { SURFACE_1 }, ink, ink),
            Look::Soft => (SELECTED, if hover { MINT } else { SELECTED_BORDER }, MINT),
        };
        let radius = if self.look == Look::Soft { 7.0 } else { 8.0 } * s;
        framed(out, r, radius, fill, border, if border == NONE { 0.0 } else { ui.hair });
        if hover && matches!(self.look, Look::Solid(..)) {
            quad(out, r, radius, white(0.16));
        }
        let cy = r.y + r.h / 2.0;
        let (pad_l, pad_r) = self.pads();
        let (mut x, mut end) = (r.x + pad_l * s, r.x + r.w - pad_r * s);
        if r.w + 0.5 >= self.width(ui) {
            let kw = self.keys_width(ui);
            end -= kw;
            if let Look::Solid(..) = self.look {
                quad(out, Rect::new(end, cy - 10.0 * s, kw, 20.0 * s), 5.0 * s, rgb(0x0D1712, 0.16));
                text(out, end + 6.0 * s, cy, self.keys, (Font::MonoBold, 11.0 * s, ink), Some(kw));
            } else {
                let [cr, cg, cb, _] = DIM;
                keycap(ui, out, end, cy, self.keys, [cr, cg, cb, if keys { 1.0 } else { 0.4 }]);
            }
            end -= 8.0 * s;
        }
        if let Some(g) = self.glyph
            && r.w >= 14.0 * s
        {
            if x + 14.0 * s > r.x + r.w {
                x = r.x + (r.w - 14.0 * s) / 2.0;
            }
            glyph(out, g, x, cy - 7.0 * s, 14.0 * s, ink);
            x += 22.0 * s;
        }
        if !self.label.is_empty() && end > x {
            text_cut(ui, out, x, cy, self.label, (Font::UiMedium, 13.0 * s, ink), end - x);
        }
        ui.hits.push((r, hit));
    }
}

pub(super) const TAKE_OVER: Button =
    Button { glyph: Some(Glyph::Person), label: "Take over", keys: "⌘.", look: Look::Solid(MINT, MINT_INK), hit: Hit::WebTakeOver };
pub(super) const HAND_BACK: Button =
    Button { glyph: Some(Glyph::Robot), label: "Hand back", keys: "⇧⌘.", look: Look::Solid(PURPLE, PURPLE_INK), hit: Hit::WebHandBack };
pub(super) const DENY: Button = Button { glyph: None, label: "Don’t allow", keys: "⌘⌫", look: Look::Outline(TEXT), hit: Hit::WebDeny };
pub(super) const ONCE: Button = Button { glyph: None, label: "Allow once", keys: "⌘↩", look: Look::Outline(ORANGE), hit: Hit::WebOnce };
pub(super) const ALWAYS: Button = Button { glyph: None, label: "Always allow this site", keys: "⇧⌘↩", look: Look::Outline(ORANGE), hit: Hit::WebAlways };
pub(super) const TRY_AGAIN: Button = Button { glyph: None, label: "Try again", keys: "⌘R", look: Look::Soft, hit: Hit::WebRetry };
pub(super) const GO_BACK: Button = Button { glyph: None, label: "Go back", keys: "⌘[", look: Look::Soft, hit: Hit::WebBack };
pub(super) const EDIT_ADDRESS: Button = Button { glyph: None, label: "Edit address", keys: "⌘L", look: Look::Soft, hit: Hit::WebAddress };

// Glyphs --------------------------------------------------------------------

/// The design's stroke icons of a web pane. Those the Git panel has too
/// are drawn by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Glyph {
    Git(Icon),
    Back,
    Forward,
    Reload,
    External,
    Globe,
    /// A server on this Mac.
    Server,
    Robot,
    Person,
    Ask,
    Pointer,
    Letter,
    Lines,
    Picture,
}

/// `g` in a square of `size` with its top left at (`x`, `y`), on the same
/// 24 unit grid as the design's drawings.
pub(in crate::ui) fn glyph(out: &mut Vec<Prim>, g: Glyph, x: f32, y: f32, size: f32, c: Rgba) {
    let mut p = Pen { out, x, y, u: size / 24.0, c };
    match g {
        Glyph::Git(icon) => widgets::icon(p.out, icon, x, y, size, c),
        Glyph::Back => p.line(&[(15.0, 5.0), (8.0, 12.0), (15.0, 19.0)]),
        Glyph::Forward => p.line(&[(9.0, 5.0), (16.0, 12.0), (9.0, 19.0)]),
        Glyph::Reload => {
            // Seven eighths of a circle, clockwise from the right.
            let arc: Vec<(f32, f32)> =
                (0..=21).map(|k| (k as f32 * 15.0).to_radians()).map(|a| (12.0 + 7.0 * a.cos(), 12.0 + 7.0 * a.sin())).collect();
            p.line(&arc);
            p.line(&[(19.0, 4.0), (19.0, 8.0), (15.0, 8.0)]);
        }
        Glyph::External => {
            p.line(&[(14.0, 4.0), (20.0, 4.0), (20.0, 10.0)]);
            p.line(&[(20.0, 4.0), (11.0, 13.0)]);
            p.line(&[(18.0, 14.0), (18.0, 20.0), (4.0, 20.0), (4.0, 6.0), (10.0, 6.0)]);
        }
        Glyph::Globe => {
            p.rect(3.5, 3.5, 17.0, 17.0, 8.5);
            p.line(&[(3.5, 12.0), (20.5, 12.0)]);
            p.line(&[(12.0, 3.5), (8.0, 12.0), (12.0, 20.5), (16.0, 12.0), (12.0, 3.5)]);
        }
        Glyph::Server => {
            for top in [5.0, 13.0] {
                p.rect(4.0, top, 16.0, 6.0, 2.0);
                p.line(&[(8.0, top + 3.0), (9.0, top + 3.0)]);
            }
        }
        Glyph::Robot => {
            p.rect(4.0, 6.0, 16.0, 12.0, 3.0);
            p.line(&[(8.0, 11.0), (8.0, 13.0)]);
            p.line(&[(16.0, 11.0), (16.0, 13.0)]);
            p.line(&[(12.0, 3.0), (12.0, 6.0)]);
        }
        Glyph::Person => {
            p.rect(8.5, 4.5, 7.0, 7.0, 3.5);
            p.line(&[(5.0, 20.0), (5.0, 17.0), (19.0, 17.0), (19.0, 20.0)]);
        }
        Glyph::Ask => {
            p.rect(4.0, 4.0, 16.0, 16.0, 8.0);
            p.line(&[(12.0, 7.6), (12.0, 13.2)]);
            p.line(&[(12.0, 16.2), (12.0, 16.2)]);
        }
        Glyph::Pointer => p.line(&[(6.0, 4.0), (18.0, 11.0), (13.0, 13.0), (11.0, 18.0), (6.0, 4.0)]),
        Glyph::Letter => {
            p.line(&[(5.0, 6.0), (19.0, 6.0)]);
            p.line(&[(12.0, 6.0), (12.0, 19.0)]);
        }
        Glyph::Lines => {
            p.line(&[(5.0, 6.0), (19.0, 6.0)]);
            p.line(&[(5.0, 11.0), (19.0, 11.0)]);
            p.line(&[(5.0, 16.0), (14.0, 16.0)]);
        }
        Glyph::Picture => {
            p.rect(4.0, 5.0, 16.0, 14.0, 2.5);
            p.line(&[(5.0, 17.0), (10.0, 11.0), (14.0, 15.0), (16.0, 13.0), (19.0, 16.0)]);
        }
    }
}

/// Draws strokes 2 units wide on a 24 unit grid.
pub(in crate::ui) struct Pen<'a> {
    pub(in crate::ui) out: &'a mut Vec<Prim>,
    pub(in crate::ui) x: f32,
    pub(in crate::ui) y: f32,
    /// Pixels per unit.
    pub(in crate::ui) u: f32,
    pub(in crate::ui) c: Rgba,
}

impl Pen<'_> {
    /// The edge of a rounded rect.
    pub(in crate::ui) fn rect(&mut self, gx: f32, gy: f32, gw: f32, gh: f32, gr: f32) {
        let u = self.u;
        let r = Rect::new(self.x + (gx - 1.0) * u, self.y + (gy - 1.0) * u, (gw + 2.0) * u, (gh + 2.0) * u);
        framed(self.out, r, (gr + 1.0) * u, NONE, self.c, 2.0 * u);
    }

    /// Strokes through `points`, with round ends: level and upright ones in
    /// one piece, slanted ones as dots along them.
    pub(in crate::ui) fn line(&mut self, points: &[(f32, f32)]) {
        let (w, x, y, u) = (2.0 * self.u, self.x, self.y, self.u);
        let at = |(gx, gy): (f32, f32)| (x + gx * u, y + gy * u);
        for pair in points.windows(2) {
            let (a, b) = (at(pair[0]), at(pair[1]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            if dx.abs() < 0.01 || dy.abs() < 0.01 {
                let r = Rect::new(a.0.min(b.0) - w / 2.0, a.1.min(b.1) - w / 2.0, dx.abs() + w, dy.abs() + w);
                quad(self.out, r, w / 2.0, self.c);
                continue;
            }
            let steps = (dx.hypot(dy) / (w * 0.35)).ceil().max(1.0) as usize;
            for k in 0..=steps {
                let t = k as f32 / steps as f32;
                quad(self.out, Rect::new(a.0 + dx * t - w / 2.0, a.1 + dy * t - w / 2.0, w, w), w / 2.0, self.c);
            }
        }
    }
}
