//! Unicode placeholders of the kitty graphics protocol.
//!
//! A program shows an image by writing U+10EEEE into every cell the image
//! should cover, as ordinary text. The cell's foreground colour names the
//! image, its underline colour the placement, and combining diacritics give
//! the row and column of the slice of the image that cell shows. Since the
//! cells are plain text, programs (and multiplexers) move them around like any
//! other text, and the image follows without any graphics command.
//!
//! The image is set up beforehand with a virtual placement (`U=1`), which
//! only says how many cells the whole image spans; the image is fit into that
//! box keeping its aspect ratio, centred.

use nyx_vt::{Color, ColorKind};

/// The placeholder character.
pub const PLACEHOLDER: char = '\u{10EEEE}';

/// Diacritics encoding the numbers 0, 1, 2, ... in rows, columns and the most
/// significant byte of the image id, from kitty's `rowcolumn-diacritics.txt`.
/// Sorted, so a binary search finds the number.
static DIACRITICS: [u32; 297] = [
    0x0305, 0x030D, 0x030E, 0x0310, 0x0312, 0x033D, 0x033E, 0x033F, 0x0346, 0x034A, 0x034B, 0x034C,
    0x0350, 0x0351, 0x0352, 0x0357, 0x035B, 0x0363, 0x0364, 0x0365, 0x0366, 0x0367, 0x0368, 0x0369,
    0x036A, 0x036B, 0x036C, 0x036D, 0x036E, 0x036F, 0x0483, 0x0484, 0x0485, 0x0486, 0x0487, 0x0592,
    0x0593, 0x0594, 0x0595, 0x0597, 0x0598, 0x0599, 0x059C, 0x059D, 0x059E, 0x059F, 0x05A0, 0x05A1,
    0x05A8, 0x05A9, 0x05AB, 0x05AC, 0x05AF, 0x05C4, 0x0610, 0x0611, 0x0612, 0x0613, 0x0614, 0x0615,
    0x0616, 0x0617, 0x0657, 0x0658, 0x0659, 0x065A, 0x065B, 0x065D, 0x065E, 0x06D6, 0x06D7, 0x06D8,
    0x06D9, 0x06DA, 0x06DB, 0x06DC, 0x06DF, 0x06E0, 0x06E1, 0x06E2, 0x06E4, 0x06E7, 0x06E8, 0x06EB,
    0x06EC, 0x0730, 0x0732, 0x0733, 0x0735, 0x0736, 0x073A, 0x073D, 0x073F, 0x0740, 0x0741, 0x0743,
    0x0745, 0x0747, 0x0749, 0x074A, 0x07EB, 0x07EC, 0x07ED, 0x07EE, 0x07EF, 0x07F0, 0x07F1, 0x07F3,
    0x0816, 0x0817, 0x0818, 0x0819, 0x081B, 0x081C, 0x081D, 0x081E, 0x081F, 0x0820, 0x0821, 0x0822,
    0x0823, 0x0825, 0x0826, 0x0827, 0x0829, 0x082A, 0x082B, 0x082C, 0x082D, 0x0951, 0x0953, 0x0954,
    0x0F82, 0x0F83, 0x0F86, 0x0F87, 0x135D, 0x135E, 0x135F, 0x17DD, 0x193A, 0x1A17, 0x1A75, 0x1A76,
    0x1A77, 0x1A78, 0x1A79, 0x1A7A, 0x1A7B, 0x1A7C, 0x1B6B, 0x1B6D, 0x1B6E, 0x1B6F, 0x1B70, 0x1B71,
    0x1B72, 0x1B73, 0x1CD0, 0x1CD1, 0x1CD2, 0x1CDA, 0x1CDB, 0x1CE0, 0x1DC0, 0x1DC1, 0x1DC3, 0x1DC4,
    0x1DC5, 0x1DC6, 0x1DC7, 0x1DC8, 0x1DC9, 0x1DCB, 0x1DCC, 0x1DD1, 0x1DD2, 0x1DD3, 0x1DD4, 0x1DD5,
    0x1DD6, 0x1DD7, 0x1DD8, 0x1DD9, 0x1DDA, 0x1DDB, 0x1DDC, 0x1DDD, 0x1DDE, 0x1DDF, 0x1DE0, 0x1DE1,
    0x1DE2, 0x1DE3, 0x1DE4, 0x1DE5, 0x1DE6, 0x1DFE, 0x20D0, 0x20D1, 0x20D4, 0x20D5, 0x20D6, 0x20D7,
    0x20DB, 0x20DC, 0x20E1, 0x20E7, 0x20E9, 0x20F0, 0x2CEF, 0x2CF0, 0x2CF1, 0x2DE0, 0x2DE1, 0x2DE2,
    0x2DE3, 0x2DE4, 0x2DE5, 0x2DE6, 0x2DE7, 0x2DE8, 0x2DE9, 0x2DEA, 0x2DEB, 0x2DEC, 0x2DED, 0x2DEE,
    0x2DEF, 0x2DF0, 0x2DF1, 0x2DF2, 0x2DF3, 0x2DF4, 0x2DF5, 0x2DF6, 0x2DF7, 0x2DF8, 0x2DF9, 0x2DFA,
    0x2DFB, 0x2DFC, 0x2DFD, 0x2DFE, 0x2DFF, 0xA66F, 0xA67C, 0xA67D, 0xA6F0, 0xA6F1, 0xA8E0, 0xA8E1,
    0xA8E2, 0xA8E3, 0xA8E4, 0xA8E5, 0xA8E6, 0xA8E7, 0xA8E8, 0xA8E9, 0xA8EA, 0xA8EB, 0xA8EC, 0xA8ED,
    0xA8EE, 0xA8EF, 0xA8F0, 0xA8F1, 0xAAB0, 0xAAB2, 0xAAB3, 0xAAB7, 0xAAB8, 0xAABE, 0xAABF, 0xAAC1,
    0xFE20, 0xFE21, 0xFE22, 0xFE23, 0xFE24, 0xFE25, 0xFE26, 0x10A0F, 0x10A38, 0x1D185, 0x1D186,
    0x1D187, 0x1D188, 0x1D189, 0x1D1AA, 0x1D1AB, 0x1D1AC, 0x1D1AD, 0x1D242, 0x1D243, 0x1D244,
];

/// Number encoded by a row/column diacritic.
pub fn diacritic(c: char) -> Option<u32> {
    DIACRITICS.binary_search(&(c as u32)).ok().map(|i| i as u32)
}

/// Diacritic encoding `n`, for tests and tools that write placeholders.
pub fn diacritic_char(n: u32) -> Option<char> {
    DIACRITICS.get(n as usize).and_then(|&c| char::from_u32(c))
}

/// Number a colour stands for: 24-bit colours give `(r << 16) | (g << 8) | b`,
/// palette colours their index. The default colours give 0, which is not an id.
pub fn color_id(color: Color) -> u32 {
    match color.kind() {
        ColorKind::Rgb(rgb) => (rgb.r as u32) << 16 | (rgb.g as u32) << 8 | rgb.b as u32,
        ColorKind::Indexed(index) => index as u32,
        ColorKind::Default => 0,
    }
}

/// One placeholder cell of a screen row.
#[derive(Clone, Copy, Debug)]
pub struct Cell<'a> {
    /// Screen column.
    pub col: usize,
    /// `color_id` of the foreground: the low 24 bits of the image id.
    pub fg: u32,
    /// `color_id` of the underline colour: the placement id, 0 for any.
    pub underline: u32,
    /// Combining characters on the cell.
    pub marks: &'a [char],
}

/// Row and column of the image slice in a cell, and the most significant
/// byte of the image id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub row: u32,
    pub col: u32,
    pub msb: u32,
}

/// Values of the leading diacritics: row, column, most significant id byte.
/// Decoding stops at the first mark that is not in the table.
pub fn decode(marks: &[char]) -> [Option<u32>; 3] {
    let mut out = [None; 3];
    for (slot, &c) in out.iter_mut().zip(marks) {
        match diacritic(c) {
            Some(v) => *slot = Some(v),
            None => break,
        }
    }
    out
}

/// Position of `cell`, taking what its diacritics leave out from `left`, the
/// placeholder cell directly to its left (foreground, underline, position),
/// following the rules of the protocol. Without a usable left neighbour,
/// missing values are 0.
pub fn infer(cell: &Cell<'_>, left: Option<(u32, u32, Position)>) -> Position {
    let [row, col, msb] = decode(cell.marks);
    let left = left
        .filter(|l| l.0 == cell.fg && l.1 == cell.underline)
        .map(|l| l.2);
    let next = |p: Position| p.col.saturating_add(1);
    match (row, col, msb, left) {
        (Some(row), Some(col), Some(msb), _) => Position { row, col, msb },
        (None, _, _, Some(p)) => Position {
            row: p.row,
            col: next(p),
            msb: p.msb,
        },
        (Some(row), None, _, Some(p)) if p.row == row => Position {
            row,
            col: next(p),
            msb: p.msb,
        },
        (Some(row), Some(col), None, Some(p))
            if p.row == row && p.col.checked_add(1) == Some(col) =>
        {
            Position {
                row,
                col,
                msb: p.msb,
            }
        }
        _ => Position {
            row: row.unwrap_or(0),
            col: col.unwrap_or(0),
            msb: msb.unwrap_or(0),
        },
    }
}

/// Image id of a cell: the foreground's 24 bits plus the most significant
/// byte. `None` for 0 and for ids that do not fit in 32 bits.
pub fn image_id(fg: u32, msb: u32) -> Option<u32> {
    if msb > 0xFF {
        return None;
    }
    Some(msb << 24 | (fg & 0xFF_FFFF)).filter(|&id| id != 0)
}

/// How an image fills the cell box of its virtual placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Box size in cells.
    pub cols: u32,
    pub rows: u32,
    /// Cell size in pixels.
    cell: (f32, f32),
    /// Image rectangle inside the box, in pixels: x, y, width, height.
    rect: [f32; 4],
    /// Source rectangle in image pixels.
    src: [f32; 4],
}

impl Fit {
    /// Fits source rectangle `src` (image pixels) into a box of `cols` by
    /// `rows` cells. A size of 0 is computed from the image and cell sizes
    /// (keeping the aspect ratio when the other one is given); sizes are kept
    /// within `1..=max`.
    pub fn new(src: [f32; 4], cols: u32, rows: u32, cell: (f32, f32), max: u32) -> Option<Self> {
        let [_, _, sw, sh] = src;
        let (cw, ch) = (cell.0.max(1.0), cell.1.max(1.0));
        if !(sw >= 1.0 && sh >= 1.0 && sw.is_finite() && sh.is_finite()) {
            return None;
        }
        // `as` saturates, and NaN becomes 0, so the clamp keeps this in range.
        let cells = |v: f32| (v.ceil() as u32).clamp(1, max.max(1));
        let (cols, rows) = match (cols.min(max), rows.min(max)) {
            (0, 0) => (cells(sw / cw), cells(sh / ch)),
            (c, 0) => (c, cells(c as f32 * cw * sh / sw / ch)),
            (0, r) => (cells(r as f32 * ch * sw / sh / cw), r),
            (c, r) => (c, r),
        };
        let (bw, bh) = (cols as f32 * cw, rows as f32 * ch);
        let scale = (bw / sw).min(bh / sh);
        let (w, h) = (sw * scale, sh * scale);
        Some(Self {
            cols,
            rows,
            cell: (cw, ch),
            rect: [(bw - w) / 2.0, (bh - h) / 2.0, w, h],
            src,
        })
    }

    /// What `n` cells starting at column `col` of box row `row` show: the
    /// source rectangle in image pixels and the destination in cells,
    /// relative to the top-left of the first cell. `None` when those cells
    /// show nothing (outside the box, or in the margin left by fitting).
    pub fn slice(&self, row: u32, col: u32, n: u32) -> Option<([f32; 4], [f32; 4])> {
        if row >= self.rows || col >= self.cols || n == 0 {
            return None;
        }
        let n = n.min(self.cols - col);
        let (cw, ch) = self.cell;
        let [rx, ry, rw, rh] = self.rect;
        let (x0, y0) = (col as f32 * cw, row as f32 * ch);
        let (x1, y1) = (x0 + n as f32 * cw, y0 + ch);
        let (ix0, iy0) = (x0.max(rx), y0.max(ry));
        let (ix1, iy1) = (x1.min(rx + rw), y1.min(ry + rh));
        if ix1 <= ix0 || iy1 <= iy0 {
            return None;
        }
        let [sx, sy, sw, _] = self.src;
        let scale = rw / sw;
        let src = [
            sx + (ix0 - rx) / scale,
            sy + (iy0 - ry) / scale,
            (ix1 - ix0) / scale,
            (iy1 - iy0) / scale,
        ];
        let dst = [
            (ix0 - x0) / cw,
            (iy0 - y0) / ch,
            (ix1 - ix0) / cw,
            (iy1 - iy0) / ch,
        ];
        Some((src, dst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(fg: u32, underline: u32, marks: &[char]) -> Cell<'_> {
        Cell {
            col: 0,
            fg,
            underline,
            marks,
        }
    }

    fn d(n: u32) -> char {
        diacritic_char(n).unwrap()
    }

    #[test]
    fn diacritics_decode() {
        assert_eq!(diacritic('\u{0305}'), Some(0));
        assert_eq!(diacritic('\u{030D}'), Some(1));
        assert_eq!(diacritic('\u{030E}'), Some(2));
        assert_eq!(diacritic('\u{0310}'), Some(3));
        assert_eq!(diacritic('\u{0312}'), Some(4));
        assert_eq!(diacritic('\u{1D244}'), Some(296));
        assert_eq!(diacritic('\u{0300}'), None);
        assert_eq!(diacritic('a'), None);
        for n in 0..297 {
            assert_eq!(diacritic(d(n)), Some(n));
        }
        assert_eq!(diacritic_char(297), None);
        assert_eq!(decode(&[d(3), d(7), d(2)]), [Some(3), Some(7), Some(2)]);
        assert_eq!(decode(&[d(3)]), [Some(3), None, None]);
        // An unknown mark ends the numbers.
        assert_eq!(decode(&[d(3), '\u{0300}', d(1)]), [Some(3), None, None]);
        assert_eq!(decode(&[]), [None; 3]);
    }

    #[test]
    fn colors_give_ids() {
        assert_eq!(color_id(Color::rgb(222, 9, 128)), 0xDE0980);
        assert_eq!(color_id(Color::indexed(42)), 42);
        assert_eq!(color_id(Color::indexed(1)), 1);
        assert_eq!(color_id(Color::indexed(15)), 15);
        assert_eq!(color_id(Color::DEFAULT), 0);
        assert_eq!(image_id(42, 0), Some(42));
        assert_eq!(image_id(42, 2), Some(42 + (2 << 24)));
        assert_eq!(image_id(0xFFFFFF, 255), Some(u32::MAX));
        // Ids that need more than 32 bits, and id 0, name no image.
        assert_eq!(image_id(1, 256), None);
        assert_eq!(image_id(1, 296), None);
        assert_eq!(image_id(0, 0), None);
    }

    #[test]
    fn missing_diacritics_are_inferred_from_the_left() {
        let p = |row, col, msb| Position { row, col, msb };
        // All given.
        assert_eq!(infer(&cell(5, 0, &[d(1), d(2), d(3)]), None), p(1, 2, 3));
        // Nothing given: next column of the left cell, same row and byte.
        let left = Some((5, 0, p(1, 2, 3)));
        assert_eq!(infer(&cell(5, 0, &[]), left), p(1, 3, 3));
        // Different colours: no inference.
        assert_eq!(infer(&cell(6, 0, &[]), left), p(0, 0, 0));
        assert_eq!(infer(&cell(5, 9, &[]), left), p(0, 0, 0));
        assert_eq!(infer(&cell(5, 0, &[]), None), p(0, 0, 0));
        // Only the row: column follows when the row matches.
        assert_eq!(infer(&cell(5, 0, &[d(1)]), left), p(1, 3, 3));
        assert_eq!(infer(&cell(5, 0, &[d(2)]), left), p(2, 0, 0));
        // Row and column: the byte follows only for the next column.
        assert_eq!(infer(&cell(5, 0, &[d(1), d(3)]), left), p(1, 3, 3));
        assert_eq!(infer(&cell(5, 0, &[d(1), d(4)]), left), p(1, 4, 0));
        // The 2x3 example of the protocol: only the first column has a row.
        let mut prev = None;
        let mut got = Vec::new();
        for marks in [&[d(1)][..], &[], &[]] {
            let pos = infer(&cell(42, 0, marks), prev);
            prev = Some((42, 0, pos));
            got.push((pos.row, pos.col));
        }
        assert_eq!(got, [(1, 0), (1, 1), (1, 2)]);
        // Columns do not overflow.
        assert_eq!(
            infer(&cell(5, 0, &[]), Some((5, 0, p(0, u32::MAX, 0)))).col,
            u32::MAX
        );
    }

    #[test]
    fn image_fits_the_box_centred() {
        let src = [0.0, 0.0, 240.0, 160.0];
        // Same aspect as the box: fills it.
        let fit = Fit::new(src, 24, 8, (14.0, 28.0), 1000).unwrap();
        assert_eq!((fit.cols, fit.rows), (24, 8));
        let (s, dst) = fit.slice(0, 0, 24).unwrap();
        assert_eq!(dst, [0.0, 0.0, 24.0, 1.0]);
        assert!(
            (s[2] - 240.0).abs() < 1e-3 && (s[3] - 20.0).abs() < 1e-3,
            "{s:?}"
        );
        // A box wider than the image: margins left and right, nothing there.
        let fit = Fit::new([0.0, 0.0, 100.0, 100.0], 4, 1, (10.0, 20.0), 1000).unwrap();
        assert_eq!(fit.slice(0, 0, 1), None);
        let (s, dst) = fit.slice(0, 1, 2).unwrap();
        assert_eq!(dst, [0.0, 0.0, 2.0, 1.0]);
        assert_eq!(s, [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(fit.slice(0, 3, 1), None);
        // A box taller than the image: centred vertically.
        let fit = Fit::new([0.0, 0.0, 100.0, 50.0], 1, 1, (10.0, 20.0), 1000).unwrap();
        let (s, dst) = fit.slice(0, 0, 1).unwrap();
        assert_eq!(dst, [0.0, 0.375, 1.0, 0.25]);
        assert_eq!(s, [0.0, 0.0, 100.0, 50.0]);
        // Outside the box.
        assert_eq!(fit.slice(1, 0, 1), None);
        assert_eq!(fit.slice(0, 1, 1), None);
        assert_eq!(fit.slice(0, 0, 0), None);
    }

    #[test]
    fn box_size_is_computed_when_missing() {
        let src = [0.0, 0.0, 240.0, 160.0];
        let size = |c, r| {
            let f = Fit::new(src, c, r, (14.0, 28.0), 1000).unwrap();
            (f.cols, f.rows)
        };
        assert_eq!(size(0, 0), (18, 6));
        assert_eq!(size(24, 0), (24, 8));
        assert_eq!(size(0, 8), (24, 8));
        // Hostile sizes stay bounded.
        assert_eq!(size(u32::MAX, u32::MAX), (1000, 1000));
        assert_eq!(size(u32::MAX, 0), (1000, 334));
        assert_eq!(
            Fit::new([0.0, 0.0, 1.0, 100000.0], 1, 0, (14.0, 28.0), 1000).map(|f| f.rows),
            Some(1000)
        );
        assert_eq!(
            Fit::new([0.0, 0.0, 0.0, 10.0], 1, 1, (14.0, 28.0), 1000),
            None
        );
        assert_eq!(
            Fit::new([0.0, 0.0, f32::NAN, 10.0], 1, 1, (14.0, 28.0), 1000),
            None
        );
    }
}
