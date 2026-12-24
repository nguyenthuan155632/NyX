//! A pane's visible grid, copied out of its terminal row by row.

use super::*;

/// A run of `RowSnap::text` with one style.
pub(super) struct Span {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) fg: Rgb,
    pub(super) bold: bool,
    pub(super) italic: bool,
}

/// What a pane's snapshot depends on besides the terminal: when it changes,
/// every row is copied out again.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct SnapKey {
    pub(super) metrics: CellMetrics,
    pub(super) baseline: f32,
    pub(super) focused: bool,
    /// The hovered link's first and last cell, underlined.
    pub(super) link: Option<(Point, Point)>,
}

/// One viewport row, copied out under the terminal lock. Kept from frame to
/// frame and refreshed only when the terminal reports the row as damaged.
/// Coordinates are relative to the pane's top-left pixel.
#[derive(Default)]
pub(super) struct RowSnap {
    pub(super) text: String,
    /// Cell column of each byte of `text`.
    pub(super) cols: Vec<u16>,
    pub(super) spans: Vec<Span>,
    /// The cells' own backgrounds: drawn first, under search matches.
    pub(super) rects: Vec<TermRect>,
    /// What is drawn over the backgrounds and the search matches: the
    /// selection, the block cursor, decorations and box-drawing shapes.
    pub(super) fore: Vec<TermRect>,
    /// Key of the shaped text in `PaneCache::rows`.
    pub(super) hash: u64,
    /// Nothing to shape: only spaces.
    pub(super) blank: bool,
}

/// A pane's visible grid. The vectors are reused, so a frame that copies
/// rows does not allocate once they have grown to size.
#[derive(Default)]
pub(super) struct PaneSnap {
    /// False until the first copy, and after anything that makes the cached
    /// rows unusable.
    pub(super) valid: bool,
    key: Option<SnapKey>,
    cols: usize,
    pub(super) rows: Vec<RowSnap>,
    /// Drawn after the rows' rects.
    pub(super) cursor: Rects,
    /// Top-left pixel of the cursor cell when it is in view.
    pub(super) cursor_cell: Option<(f32, f32)>,
    /// The terminal's default background (the theme's unless the program
    /// changed it with OSC 11).
    pub(super) bg: Rgb,
    /// Images in view.
    pub(super) images: ImageFrame,
    /// Backgrounds of the search matches on these rows.
    pub(super) matches: Vec<TermRect>,
}

/// Everything about the cursor a row copy needs.
pub(super) struct CursorDraw {
    /// Viewport row and column, if the cursor is in view.
    pub(super) at: Option<(usize, usize)>,
    pub(super) shape: CursorShape,
    pub(super) color: Rgb,
}

impl PaneSnap {
    /// Copies the rows that changed since the last copy (all of them when
    /// `key` changed or the terminal says so).
    pub(super) fn update(&mut self, term: &Terminal, theme: &Theme, key: SnapKey) {
        let lines = term.lines();
        let bg = term.palette().background().to_array();
        let full = !self.valid
            || self.key != Some(key)
            || self.bg != bg
            || self.rows.len() != lines
            || self.cols != term.cols();
        self.valid = true;
        self.bg = bg;
        self.key = Some(key);
        self.cols = term.cols();
        self.rows.resize_with(lines, RowSnap::default);

        let palette = term.palette();
        let offset = term.display_offset() as i32;
        let cursor = term.cursor();
        let row = cursor.line as i32 + offset;
        let at = (0..lines as i32).contains(&row).then_some((row as usize, cursor.col));
        let shape = if at.is_none() {
            CursorShape::Hidden
        } else if !key.focused && cursor.shape != CursorShape::Hidden {
            CursorShape::HollowBlock
        } else {
            cursor.shape
        };
        let cur = CursorDraw {
            at,
            shape,
            color: palette.cursor().map_or(theme.cursor, |c| c.to_array()),
        };
        // The cursor's rows (old and new) are always among the damaged ones,
        // so its shapes are made again below.
        self.cursor.0.clear();
        self.cursor_cell = None;

        let (cursor, cell) = (&mut self.cursor, &mut self.cursor_cell);
        match term.damage() {
            Damage::Rows(damaged) if !full => {
                for y in damaged {
                    self.rows[y].copy(term, y, theme, key, &cur, cursor, cell);
                }
            }
            _ => {
                for (y, row) in self.rows.iter_mut().enumerate() {
                    row.copy(term, y, theme, key, &cur, cursor, cell);
                }
            }
        }
    }
}

impl RowSnap {
    /// Copies viewport row `y`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn copy(
        &mut self,
        term: &Terminal,
        y: usize,
        theme: &Theme,
        key: SnapKey,
        cur: &CursorDraw,
        cursor: &mut Rects,
        cursor_cell: &mut Option<(f32, f32)>,
    ) {
        self.text.clear();
        self.cols.clear();
        self.spans.clear();
        self.rects.clear();
        self.fore.clear();
        let m = key.metrics;
        let t = line_px(m);
        let baseline = key.baseline;
        let palette = term.palette();
        // Cells in the default background draw nothing: the pane's
        // backdrop (or the glass) shows.
        let default_bg = palette.background().to_array();
        let selection = term.selection_range();
        let line = y as i32 - term.display_offset() as i32;
        let row: &Row = term.viewport_row(y);
        let mut rects = Rects(std::mem::take(&mut self.rects));
        let mut fore = Rects(std::mem::take(&mut self.fore));
        let py = y as f32 * m.cell_h;
        // A cursor on the right half of a wide character (CUB after it, or
        // CUP to that column) is drawn on the character's first column.
        let cursor_col = cur.at.filter(|&(cy, _)| cy == y).map(|(_, cx)| {
            let spacer = row
                .cells()
                .get(cx)
                .is_some_and(|c| c.flags.contains(Flags::WIDE_SPACER));
            if spacer && cx > 0 { cx - 1 } else { cx }
        });

        for (x, cell) in row.cells().iter().enumerate() {
            let flags = cell.flags;
            if flags.contains(Flags::WIDE_SPACER) {
                continue;
            }
            let px = x as f32 * m.cell_w;
            let cw = if flags.contains(Flags::WIDE) {
                2.0 * m.cell_w
            } else {
                m.cell_w
            };

            let mut fg = palette.resolve(cell.fg, true).to_array();
            let mut bg = palette.resolve(cell.bg, false).to_array();
            if flags.contains(Flags::DIM) {
                fg = dim(fg);
            }
            if flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if bg != default_bg {
                rects.push(px, py, px + cw, py + m.cell_h, bg);
            }
            // The selection and the block cursor fill the cell over any
            // search match; the cell's own background stays under it.
            let mut over = None;
            if selection.is_some_and(|s| s.contains(Point::new(line, x))) {
                over = Some(theme.selection);
            }
            if cursor_col == Some(x) {
                *cursor_cell = Some((px, py));
                match cur.shape {
                    CursorShape::Block => (fg, over) = (default_bg, Some(cur.color)),
                    CursorShape::Beam => cursor.push(px, py, px + t, py + m.cell_h, cur.color),
                    CursorShape::Underline => {
                        cursor.push(px, py + m.cell_h - t, px + cw, py + m.cell_h, cur.color)
                    }
                    CursorShape::HollowBlock => cursor.outline(px, py, cw, m.cell_h, t, cur.color),
                    CursorShape::Hidden => {}
                }
            }
            if let Some(fill) = over {
                fore.push(px, py, px + cw, py + m.cell_h, fill);
            }
            let in_link = key
                .link
                .is_some_and(|(a, b)| (a..=b).contains(&Point::new(line, x)));
            if flags.underline() != UnderlineStyle::None || in_link {
                let uy = (baseline + t).min(m.cell_h - t);
                fore.push(px, py + uy, px + cw, py + uy + t, fg);
            }
            if flags.contains(Flags::STRIKE) {
                let sy = baseline - m.font_px * 0.3;
                fore.push(px, py + sy, px + cw, py + sy + t, fg);
            }

            let start = self.text.len();
            let marks = row.zerowidth(x);
            // A literal tab can be stored in the first cell of a tab stop.
            // Image placeholder cells show a slice of an image (drawn from
            // the pane's image draws), never their private-use glyph or
            // diacritics. A paragraph separator would start a second line
            // in the row's one-line buffer.
            if flags.intersects(Flags::HIDDEN | Flags::LEADING_SPACER)
                || cell.ch.is_control()
                || breaks_paragraph(cell.ch)
                || cell.ch == PLACEHOLDER
                || box_rects(&mut fore, cell.ch, px, py, m, fg)
                || (marks.is_empty() && media_shape(&mut fore, cell.ch, px, py, m, fg))
            {
                self.text.push(' ');
            } else {
                self.text.push(cell.ch);
                self.text.extend(marks.iter().filter(|&&c| !breaks_paragraph(c)));
            }

            let end = self.text.len();
            let col = u16::try_from(x).unwrap_or(u16::MAX);
            self.cols.resize(end, col);
            let space = &self.text[start..] == " ";
            let (bold, italic) = (flags.contains(Flags::BOLD), flags.contains(Flags::ITALIC));
            match self.spans.last_mut() {
                Some(s) if space || (s.fg, s.bold, s.italic) == (fg, bold, italic) => s.end = end,
                last => {
                    // The shaper joins runs that differ only in colour, so a
                    // ligature could span two styles (or the block cursor).
                    // A zero-width space between them makes them separate words.
                    let end = if last.is_some() && !self.text[..start].ends_with(' ') {
                        self.text.insert(start, ZWSP);
                        self.cols.resize(self.text.len(), col);
                        self.text.len()
                    } else {
                        end
                    };
                    self.spans.push(Span {
                        start,
                        end,
                        fg,
                        bold,
                        italic,
                    });
                }
            }
        }
        self.rects = rects.0;
        self.fore = fore.0;
        self.blank =self.text.trim_start_matches(' ').is_empty();
        let mut hasher = DefaultHasher::new();
        for s in &self.spans {
            (&self.text[s.start..s.end], s.fg, s.bold, s.italic).hash(&mut hasher);
        }
        self.hash = hasher.finish();
    }
}

/// Characters of bidi class B (paragraph separators), at which the shaper
/// ends a line. The VT handles the C0 and C1 ones as controls, so only
/// U+2029 can be stored in a cell; the rest are listed for completeness.
/// U+2028 LINE SEPARATOR is whitespace to the shaper and needs nothing.
pub(super) fn breaks_paragraph(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{1C}'..='\u{1E}' | '\u{85}' | '\u{2029}')
}
