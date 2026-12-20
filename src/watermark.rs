//! The watermark's pressed-in look, made on the CPU from the letters'
//! coverage: a faint tint inside the letters, a soft shadow inside them
//! under their top edges, and a light hairline just below them.

use crate::scene::{Rgba, rgb};

/// The letters' body: barely tinted, so the glass shows through.
pub const TINT: Rgba = rgb(0x000000, 0.07);
/// The inner shadow where it is darkest, under the top edges.
pub const SHADOW: Rgba = rgb(0x000000, 0.38);
/// The light hairline just outside the letters' bottom edges.
pub const HIGHLIGHT: Rgba = rgb(0xFFFFFF, 0.32);

/// Font size the lengths below are given at.
pub const DESIGN_SIZE: f32 = 200.0;
/// The inner shadow: how far down it is cast and how soft it is.
const SHADOW_DY: f32 = 2.0;
const SHADOW_BLUR: f32 = 1.6;
/// The hairline: how far down it is moved and how soft it is.
const HIGHLIGHT_DY: f32 = 1.5;
const HIGHLIGHT_BLUR: f32 = 0.4;

/// Room to leave on each side of the letters for the hairline, at font
/// size `size`. The shadow stays inside the letters and needs none.
pub fn margin(size: f32) -> usize {
    let k = size / DESIGN_SIZE;
    // Three box passes of radius r reach 3r.
    offset(HIGHLIGHT_DY * k) + 3 * radius(HIGHLIGHT_BLUR * k) + 2
}

/// Presses the letters whose coverage is `mask` (`w` by `h`, one byte a
/// pixel) into the surface, at font size `size`. Returns premultiplied
/// RGBA, row by row.
pub fn deboss(mask: &[u8], w: usize, h: usize, size: f32) -> Vec<u8> {
    let k = size / DESIGN_SIZE;
    let a: Vec<f32> = mask.iter().map(|&v| f32::from(v) / 255.0).collect();

    // Everything but the letters, softened and moved down, kept inside the
    // letters: dark under the edges that face up.
    let mut around: Vec<f32> = a.iter().map(|v| 1.0 - v).collect();
    blur(&mut around, w, h, radius(SHADOW_BLUR * k));
    let shade = shift(&around, w, h, 0, offset(SHADOW_DY * k), 1.0);

    // The letters moved down and softened, kept outside the letters.
    let mut lit = shift(&a, w, h, 0, offset(HIGHLIGHT_DY * k), 0.0);
    blur(&mut lit, w, h, radius(HIGHLIGHT_BLUR * k));

    let mut out = Vec::with_capacity(w * h * 4);
    for i in 0..w * h {
        let mut px = [0.0; 4];
        over(&mut px, TINT, a[i]);
        over(&mut px, SHADOW, shade[i] * a[i]);
        over(&mut px, HIGHLIGHT, lit[i] * (1.0 - a[i]));
        out.extend(px.map(|c| (c * 255.0).round() as u8));
    }
    out
}

/// A length in whole pixels, at least one.
fn offset(len: f32) -> usize {
    (len.round() as usize).max(1)
}

/// Radius of a box blur that, run three times, is close to a Gaussian of
/// standard deviation `sigma` (its variance is r(r + 1)).
fn radius(sigma: f32) -> usize {
    (((1.0 + 4.0 * sigma * sigma).sqrt() - 1.0) / 2.0).round() as usize
}

/// Lays `color` with coverage `cover` over the premultiplied `dst`.
fn over(dst: &mut [f32; 4], color: Rgba, cover: f32) {
    let a = color[3] * cover.clamp(0.0, 1.0);
    for c in 0..3 {
        dst[c] = color[c] * a + dst[c] * (1.0 - a);
    }
    dst[3] = a + dst[3] * (1.0 - a);
}

/// `src` moved right by `dx` and down by `dy`; `fill` where it moved away.
fn shift(src: &[f32], w: usize, h: usize, dx: usize, dy: usize, fill: f32) -> Vec<f32> {
    let mut out = vec![fill; w * h];
    for y in dy..h {
        for x in dx..w {
            out[y * w + x] = src[(y - dy) * w + x - dx];
        }
    }
    out
}

/// Three box blurs of radius `r` across and down; the edges repeat.
fn blur(v: &mut [f32], w: usize, h: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut line = Vec::with_capacity(w.max(h));
    for _ in 0..3 {
        for y in 0..h {
            line.clear();
            line.extend((0..w).map(|x| v[y * w + x]));
            box_line(&line, r, |x, s| v[y * w + x] = s);
        }
        for x in 0..w {
            line.clear();
            line.extend((0..h).map(|y| v[y * w + x]));
            box_line(&line, r, |y, s| v[y * w + x] = s);
        }
    }
}

/// The mean of `src` over a window of `2r + 1` around each index, the ends
/// repeated past the edges, handed to `put`.
fn box_line(src: &[f32], r: usize, mut put: impl FnMut(usize, f32)) {
    let n = src.len();
    let at = |i: isize| src[i.clamp(0, n as isize - 1) as usize];
    let r = r as isize;
    let mut sum: f32 = (-r..=r).map(at).sum();
    let scale = 1.0 / (2 * r + 1) as f32;
    for i in 0..n as isize {
        put(i as usize, sum * scale);
        sum += at(i + r + 1) - at(i - r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A filled rectangle pressed in at the design size: faintly tinted in
    /// the middle, darker just inside its top edge, lit just below it,
    /// nothing above it or far from it.
    #[test]
    fn deboss_shades_the_top_inside_and_lights_the_bottom_outside() {
        let (w, h) = (120, 100);
        let (x0, y0, x1, y1) = (30, 25, 90, 75);
        let mut mask = vec![0u8; w * h];
        for y in y0..y1 {
            mask[y * w + x0..y * w + x1].fill(255);
        }
        let px = deboss(&mask, w, h, DESIGN_SIZE);
        let at = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        let cx = (x0 + x1) / 2;
        // The body: the tint alone, faint and black.
        let middle = at(cx, (y0 + y1) / 2);
        assert!(middle[3].abs_diff((TINT[3] * 255.0).round() as u8) <= 1, "{middle:?}");
        assert_eq!(middle[0], 0);
        // Darker just inside the top edge.
        let top = at(cx, y0 + 1);
        assert!(top[3] > middle[3] + 40 && top[0] == 0, "{top:?} vs {middle:?}");
        // Lit just below the bottom edge: white, so colour equals alpha.
        let below = at(cx, y1);
        assert!(below[3] > 40 && below[0] == below[3], "{below:?}");
        // Nothing just above the top edge or far away.
        assert_eq!(at(cx, y0 - 2), [0; 4]);
        assert_eq!(at(2, 2), [0; 4]);
        assert_eq!(at(w - 3, h - 3), [0; 4]);
    }

    #[test]
    fn margin_holds_the_hairline() {
        let size = 400.0;
        let k = size / DESIGN_SIZE;
        assert!(margin(size) > offset(HIGHLIGHT_DY * k) + 3 * radius(HIGHLIGHT_BLUR * k));
        assert_eq!(radius(0.0), 0);
        assert_eq!(radius(3.2), 3);
    }
}
