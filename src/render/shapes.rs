//! Rectangles and shapes of terminal cells: box drawing, powerline
//! separators and media symbols.

use super::*;

/// Thickness of thin lines (underline, beam cursor, light box strokes).
pub(super) fn line_px(m: CellMetrics) -> f32 {
    (m.font_px / 12.0).round().max(1.0)
}

pub(super) struct TermRect {
    pub(super) x0: f32,
    pub(super) y0: f32,
    pub(super) x1: f32,
    pub(super) y1: f32,
    pub(super) color: Rgb,
    pub(super) shape: Shape,
}

impl TermRect {
    pub(super) fn new(x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb) -> Self {
        Self {
            x0,
            y0,
            x1,
            y1,
            color,
            shape: Shape::Rect,
        }
    }
}

/// What a `TermRect` fills: the whole rectangle or a shape inscribed in it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    Rect,
    Circle,
    Triangle(Dir),
    /// Powerline separators pointing right or left: an open chevron
    /// (stroke width in pixels), a half disc whose flat side is the cell
    /// edge, and the outline of that half disc.
    Chevron(Dir, u8),
    HalfDisc(Dir),
    Arc(Dir, u8),
}

/// Direction a triangle points to; the order matches the quad shader's kinds.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Dir {
    Right,
    Left,
    Up,
    Down,
}

/// Rectangles snapped to whole pixels so neighbouring cells leave no seams.
#[derive(Default)]
pub(super) struct Rects(pub(super) Vec<TermRect>);

impl Rects {
    pub(super) fn push(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb) {
        self.push_shape(x0, y0, x1, y1, color, Shape::Rect);
    }

    fn push_shape(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: Rgb, shape: Shape) {
        let (x0, y0, x1, y1) = (x0.round(), y0.round(), x1.round(), y1.round());
        if x1 > x0 && y1 > y0 {
            self.0.push(TermRect {
                x0,
                y0,
                x1,
                y1,
                color,
                shape,
            });
        }
    }

    pub(super) fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, color: Rgb) {
        self.push(x, y, x + w, y + t, color);
        self.push(x, y + h - t, x + w, y + h, color);
        self.push(x, y, x + t, y + h, color);
        self.push(x + w - t, y, x + w, y + h, color);
    }
}

/// Draws the media control symbols U+23F4..=U+23FA as plain shapes the size of
/// a monospace "●", instead of the framed "button" glyphs fallback fonts have.
/// Returns false for other chars.
pub(super) fn media_shape(rects: &mut Rects, c: char, x: f32, y: f32, m: CellMetrics, color: Rgb) -> bool {
    let (w, h) = (m.cell_w, m.cell_h);
    // A whole number of pixels so the shape is symmetric and crisp.
    let d = (w.min(h) * 0.9).round().max(3.0);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let centered = |sw: f32, sh: f32| {
        let (x0, y0) = ((cx - sw / 2.0).round(), (cy - sh / 2.0).round());
        (x0, y0, x0 + sw, y0 + sh)
    };
    let side = (d * 0.84).round();
    let narrow = (d * 0.87).round();
    let mut triangle = |dir: Dir| {
        let (sw, sh) = match dir {
            Dir::Right | Dir::Left => (narrow, d),
            Dir::Up | Dir::Down => (d, narrow),
        };
        let (x0, y0, x1, y1) = centered(sw, sh);
        rects.push_shape(x0, y0, x1, y1, color, Shape::Triangle(dir));
    };
    match c {
        '\u{23F4}' => triangle(Dir::Left),
        '\u{23F5}' => triangle(Dir::Right),
        '\u{23F6}' => triangle(Dir::Up),
        '\u{23F7}' => triangle(Dir::Down),
        '\u{23F8}' => {
            let (x0, y0, x1, y1) = centered(side, side);
            let bar = (side * 0.34).round();
            rects.push(x0, y0, x0 + bar, y1, color);
            rects.push(x1 - bar, y0, x1, y1, color);
        }
        '\u{23F9}' => {
            let (x0, y0, x1, y1) = centered(side, side);
            rects.push(x0, y0, x1, y1, color);
        }
        '\u{23FA}' => {
            let (x0, y0, x1, y1) = centered(d, d);
            rects.push_shape(x0, y0, x1, y1, color, Shape::Circle);
        }
        _ => return false,
    }
    true
}

/// Arm weights (left, right, up, down) for U+2500..=U+254B: 0 none, 1 light, 2 heavy.
/// Dashed lines (U+2504..=U+250B) are left to the font.
const BOX: &str = "\
1100 2200 0011 0022 0000 0000 0000 0000 0000 0000 0000 0000 0101 0201 0102 0202 \
1001 2001 1002 2002 0110 0210 0120 0220 1010 2010 1020 2020 0111 0211 0121 0112 \
0122 0221 0212 0222 1011 2011 1021 1012 1022 2021 2012 2022 1101 2101 1201 2201 \
1102 2102 1202 2202 1110 2110 1210 2210 1120 2120 1220 2220 1111 2111 1211 2211 \
1121 1112 1122 2121 1221 2112 1212 2221 2212 2122 1222 2222";

/// Same for the rounded corners U+256D..=U+2570 and half lines U+2574..=U+257B.
const ARCS: &str = "0101 1001 1010 0110";
const HALVES: &str = "1000 0010 0100 0001 2000 0020 0200 0002";

fn arms(c: char) -> Option<[u8; 4]> {
    let (table, i) = match c as u32 {
        n @ 0x2500..=0x254B => (BOX, n - 0x2500),
        n @ 0x256D..=0x2570 => (ARCS, n - 0x256D),
        n @ 0x2574..=0x257B => (HALVES, n - 0x2574),
        _ => return None,
    };
    let i = i as usize * 5;
    let a: [u8; 4] = table.as_bytes()[i..i + 4].try_into().ok()?;
    let a = a.map(|b| b - b'0');
    (a != [0; 4]).then_some(a)
}

/// Draws box-drawing and block characters as rectangles, and the Powerline
/// separators U+E0B0..=U+E0B7 as shapes filling the cell (fonts without
/// them would otherwise fall back to unrelated private-use glyphs). Returns
/// false for other chars.
pub(super) fn box_rects(rects: &mut Rects, c: char, x: f32, y: f32, m: CellMetrics, color: Rgb) -> bool {
    let (w, h) = (m.cell_w, m.cell_h);
    let (hw, hh) = ((w / 2.0).round(), (h / 2.0).round());
    let stroke = line_px(m) as u8;
    let mut cell = |shape| rects.push_shape(x, y, x + w, y + h, color, shape);
    match c {
        '\u{E0B0}' => cell(Shape::Triangle(Dir::Right)),
        '\u{E0B1}' => cell(Shape::Chevron(Dir::Right, stroke)),
        '\u{E0B2}' => cell(Shape::Triangle(Dir::Left)),
        '\u{E0B3}' => cell(Shape::Chevron(Dir::Left, stroke)),
        '\u{E0B4}' => cell(Shape::HalfDisc(Dir::Right)),
        '\u{E0B5}' => cell(Shape::Arc(Dir::Right, stroke)),
        '\u{E0B6}' => cell(Shape::HalfDisc(Dir::Left)),
        '\u{E0B7}' => cell(Shape::Arc(Dir::Left, stroke)),
        '\u{2580}' => rects.push(x, y, x + w, y + hh, color),
        '\u{2584}' => rects.push(x, y + hh, x + w, y + h, color),
        '\u{2588}' => rects.push(x, y, x + w, y + h, color),
        '\u{258C}' => rects.push(x, y, x + hw, y + h, color),
        '\u{2590}' => rects.push(x + hw, y, x + w, y + h, color),
        _ => {
            let Some([l, r, u, d]) = arms(c) else {
                return false;
            };
            let light = line_px(m);
            let thick = |weight: u8| weight as f32 * light;
            // The center square spans the thickest arm so corners and tees close.
            let big = thick(l.max(r).max(u).max(d));
            let (cx, cy) = (x + (w / 2.0).floor(), y + (h / 2.0).floor());
            let (bx, by) = (cx - (big / 2.0).floor(), cy - (big / 2.0).floor());
            let hline = |rects: &mut Rects, weight: u8, x0: f32, x1: f32| {
                let t = thick(weight);
                let y0 = cy - (t / 2.0).floor();
                rects.push(x0, y0, x1, y0 + t, color);
            };
            let vline = |rects: &mut Rects, weight: u8, y0: f32, y1: f32| {
                let t = thick(weight);
                let x0 = cx - (t / 2.0).floor();
                rects.push(x0, y0, x0 + t, y1, color);
            };
            hline(rects, l, x, bx + big);
            hline(rects, r, bx, x + w);
            vline(rects, u, y, by + big);
            vline(rects, d, by, y + h);
        }
    }
    true
}
