//! Inline image hooks: payload routing and per-screen placements.
//!
//! The terminal does not decode images. Kitty graphics (APC `G`), iTerm2
//! inline images (OSC 1337 `File=`) and sixel (DCS `q`) payloads are streamed
//! to a [`GraphicsHandler`] supplied by the host, which decodes them and
//! answers with [`GraphicsCommand`]s. The terminal applies those commands to
//! its placement lists: one per screen, anchored to absolute line numbers so
//! placements scroll with the text, move into scrollback, and disappear when
//! their rows are cleared or evicted.

/// Which protocol a payload belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphicsProtocol {
    /// APC `G ... ST`. Data starts after the `G`.
    Kitty,
    /// OSC `1337;File=...` (and `MultipartFile`/`FilePart`). Data starts
    /// after `1337;`.
    Iterm2,
    /// DCS `P1;P2;P3 q ... ST`. Data is the sixel body; the parameters are
    /// in [`GraphicsContext::dcs_params`].
    Sixel,
}

/// State a handler may need when a payload starts.
#[derive(Clone, Debug)]
pub struct GraphicsContext {
    /// Cursor column and screen line.
    pub cursor: (usize, usize),
    pub cols: usize,
    pub lines: usize,
    /// Cell size in pixels as last given to [`crate::Terminal::resize`].
    pub cell_px: (u16, u16),
    pub alt_screen: bool,
    /// [`crate::Terminal::alt_screen_clears`] when the payload started.
    pub alt_screen_clears: u64,
    /// Sixel only: the DCS parameters.
    pub dcs_params: Vec<u16>,
}

/// Where a placement is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Placement {
    pub image_id: u32,
    pub placement_id: u32,
    /// Absolute line of the top row still shown (see
    /// [`crate::Terminal::abs_line`]).
    pub line: u64,
    pub col: u16,
    /// Size in cells. `rows` counts the rows still shown: a scroll inside a
    /// region can cut rows off the top or the bottom of the placement.
    pub cols: u16,
    pub rows: u16,
    /// Rows of the placement's box cut off above `line` and below its last
    /// row by scrolling. The box was `clip_top + rows + clip_bottom` rows
    /// high when placed; a renderer draws only the part of the image in
    /// rows `clip_top..clip_top + rows` of it.
    pub clip_top: u16,
    pub clip_bottom: u16,
    /// Pixel offset of the image inside the top-left cell.
    pub offset_px: (u16, u16),
    /// Stacking order: negative values draw below text.
    pub z: i32,
}

/// What to delete.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeleteTarget {
    /// Every placement on the active screen.
    All,
    /// Every placement of an image.
    Image(u32),
    /// One placement.
    Placement { image_id: u32, placement_id: u32 },
    /// Placements covering a cell (column, screen line).
    AtCell(u16, u16),
    /// Placements intersecting a screen line.
    Row(u16),
    /// Placements intersecting a column.
    Column(u16),
    /// Placements with this z-index.
    ZIndex(i32),
}

/// A handler's answer to a payload.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum GraphicsCommand {
    /// Place an image at the cursor. With `move_cursor` the cursor moves
    /// below/right of the image as the protocols specify (to the column after
    /// the image on its last row, scrolling if needed).
    Place {
        image_id: u32,
        placement_id: u32,
        cols: u16,
        rows: u16,
        offset_px: (u16, u16),
        z: i32,
        move_cursor: bool,
    },
    /// Place an image at an explicit cell instead of the cursor.
    PlaceAt {
        image_id: u32,
        placement_id: u32,
        col: u16,
        line: u16,
        cols: u16,
        rows: u16,
        z: i32,
    },
    Delete(DeleteTarget),
    /// Bytes to send back to the program (kitty `OK`/error responses).
    Reply(Vec<u8>),
}

/// Receives inline-image payloads. Implemented by the host.
pub trait GraphicsHandler: Send {
    /// A payload starts.
    fn begin(&mut self, protocol: GraphicsProtocol, ctx: &GraphicsContext);
    /// The next piece of the payload. Pieces are borrowed from the input
    /// and can be any size, including empty.
    fn data(&mut self, chunk: &[u8]);
    /// The payload ended (`aborted` if it was cancelled by CAN/SUB). Push
    /// the resulting commands into `out`.
    fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>);
}

/// Placements of one screen.
#[derive(Clone, Debug, Default)]
pub(crate) struct Placements {
    pub(crate) list: Vec<Placement>,
}

impl Placements {
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub(crate) fn add(&mut self, p: Placement) {
        // A placement id replaces the earlier placement with the same ids.
        if p.placement_id != 0 {
            self.list
                .retain(|q| !(q.image_id == p.image_id && q.placement_id == p.placement_id));
        }
        self.list.push(p);
        self.list.sort_by_key(|q| q.z);
    }

    /// Drop placements whose rows are all older than `oldest`.
    pub(crate) fn evict_before(&mut self, oldest: u64) {
        self.list.retain(|p| p.line + p.rows.max(1) as u64 > oldest);
    }

    /// Drop placements intersecting absolute lines `lo..hi`.
    pub(crate) fn clear_lines(&mut self, lo: u64, hi: u64) {
        self.list
            .retain(|p| p.line >= hi || p.line + (p.rows.max(1) as u64) <= lo);
    }

    /// Text in absolute lines `lo..hi` moved by `delta` lines (a scroll
    /// inside a region); `end` is the line just below the screen.
    ///
    /// As in kitty, a placement moves along only when it lies wholly inside
    /// the region: one that also covers rows outside it stays where it is,
    /// because the text of those rows did not move. Rows hanging below the
    /// screen count as inside when the region reaches the screen's bottom,
    /// so an image taller than the screen scrolls up into view.
    ///
    /// Rows a scroll up pushes above the region's top, and rows a scroll
    /// down pushes below its bottom, are cut off for good: the placement
    /// keeps the rows left and counts the cut in `clip_top`/`clip_bottom`.
    /// Scrolling back the other way does not bring them back (kitty trims
    /// the image the same way). The placement goes when no row is left.
    pub(crate) fn shift_region(&mut self, lo: u64, hi: u64, end: u64, delta: i64) {
        self.list.retain_mut(|p| {
            let rows = p.rows.max(1) as u64;
            let inside = p.line >= lo && p.line < hi && (p.line + rows <= hi || hi >= end);
            if !inside {
                return true;
            }
            let mut top = p.line as i64 + delta;
            let mut bottom = top + rows as i64;
            let mut cut_top = 0;
            let mut cut_bottom = 0;
            if top < lo as i64 {
                cut_top = lo as i64 - top;
                top = lo as i64;
            }
            if delta > 0 && bottom > hi as i64 {
                cut_bottom = bottom - hi as i64;
                bottom = hi as i64;
            }
            if bottom <= top {
                return false;
            }
            p.line = top as u64;
            if cut_top > 0 || cut_bottom > 0 {
                p.rows = (bottom - top) as u16;
                p.clip_top = p.clip_top.saturating_add(cut_top as u16);
                p.clip_bottom = p.clip_bottom.saturating_add(cut_bottom as u16);
            }
            true
        });
    }

    /// Renumber the placements on lines `lo..hi` by `+n`: their rows kept
    /// their place on screen while the line numbers moved under them.
    pub(crate) fn move_lines(&mut self, lo: u64, hi: u64, n: u64) {
        for p in &mut self.list {
            if p.line >= lo && p.line < hi {
                p.line += n;
            }
        }
    }

    pub(crate) fn delete(&mut self, target: DeleteTarget, screen_top: u64) {
        let covers_line =
            |p: &Placement, abs: u64| abs >= p.line && abs < p.line + p.rows.max(1) as u64;
        let covers_col =
            |p: &Placement, c: u16| c >= p.col && (c as u32) < p.col as u32 + p.cols.max(1) as u32;
        self.list.retain(|p| match target {
            DeleteTarget::All => false,
            DeleteTarget::Image(id) => p.image_id != id,
            DeleteTarget::Placement {
                image_id,
                placement_id,
            } => !(p.image_id == image_id && p.placement_id == placement_id),
            DeleteTarget::AtCell(c, l) => {
                !(covers_col(p, c) && covers_line(p, screen_top + l as u64))
            }
            DeleteTarget::Row(l) => !covers_line(p, screen_top + l as u64),
            DeleteTarget::Column(c) => !covers_col(p, c),
            DeleteTarget::ZIndex(z) => p.z != z,
        });
    }

    /// Re-anchor after a reflow using the old→new absolute line map.
    pub(crate) fn remap(&mut self, map: &[(u64, u64)]) {
        self.list
            .retain_mut(|p| match map.binary_search_by_key(&p.line, |m| m.0) {
                Ok(i) => {
                    p.line = map[i].1;
                    true
                }
                Err(_) => false,
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pl(line: u64, rows: u16) -> Placement {
        Placement {
            image_id: 1,
            placement_id: 0,
            line,
            col: 0,
            cols: 2,
            rows,
            clip_top: 0,
            clip_bottom: 0,
            offset_px: (0, 0),
            z: 0,
        }
    }

    #[test]
    fn eviction_and_clearing() {
        let mut p = Placements::default();
        p.add(pl(10, 3));
        p.add(pl(20, 1));
        p.evict_before(12);
        assert_eq!(p.list.len(), 2);
        p.evict_before(13);
        assert_eq!(p.list.len(), 1);
        p.clear_lines(15, 21);
        assert!(p.is_empty());
    }

    #[test]
    fn region_shift() {
        let mut p = Placements::default();
        p.add(pl(5, 1));
        p.add(pl(8, 1));
        p.shift_region(5, 10, 20, -2);
        assert_eq!(p.list.len(), 1);
        assert_eq!(p.list[0].line, 6);
    }

    #[test]
    fn region_shift_clips_instead_of_dropping() {
        // Up: the top rows go above the region and are cut.
        let mut p = Placements::default();
        p.add(pl(6, 4));
        p.shift_region(5, 12, 20, -3);
        let q = p.list[0];
        assert_eq!((q.line, q.rows, q.clip_top, q.clip_bottom), (5, 2, 2, 0));
        // Back down: the cut rows stay cut, the bottom moves along.
        p.shift_region(5, 12, 20, 2);
        let q = p.list[0];
        assert_eq!((q.line, q.rows, q.clip_top, q.clip_bottom), (7, 2, 2, 0));
        // Down past the bottom: cut there.
        p.shift_region(5, 12, 20, 4);
        let q = p.list[0];
        assert_eq!((q.line, q.rows, q.clip_top, q.clip_bottom), (11, 1, 2, 1));
        // Gone once no row is left.
        p.shift_region(5, 12, 20, 1);
        assert!(p.is_empty());

        let mut p = Placements::default();
        p.add(pl(6, 4));
        p.shift_region(5, 12, 20, -5);
        assert!(p.is_empty(), "all four rows pushed out");
    }

    #[test]
    fn region_shift_leaves_placements_straddling_the_region() {
        let mut p = Placements::default();
        p.add(pl(3, 4)); // starts above the region
        p.add(pl(10, 4)); // runs past its bottom (not the screen's)
        p.shift_region(5, 12, 20, -2);
        assert_eq!(p.list[0].line, 3);
        assert_eq!(p.list[1].line, 10);
        assert!(p.list.iter().all(|q| q.rows == 4 && q.clip_top == 0));
        p.shift_region(5, 12, 20, 2);
        assert_eq!(p.list[0].line, 3);
        assert_eq!(p.list[1].line, 10);
    }

    #[test]
    fn region_shift_at_the_screen_bottom_keeps_rows_below_the_screen() {
        // A placement taller than the screen hangs below it; scrolling up
        // brings those rows into view.
        let mut p = Placements::default();
        p.add(pl(3, 12));
        p.shift_region(0, 10, 10, -5);
        let q = p.list[0];
        assert_eq!((q.line, q.rows, q.clip_top, q.clip_bottom), (0, 10, 2, 0));
        // A scroll down cuts what goes below the screen.
        p.shift_region(0, 10, 10, 1);
        let q = p.list[0];
        assert_eq!((q.line, q.rows, q.clip_top, q.clip_bottom), (1, 9, 2, 1));
    }

    #[test]
    fn replace_same_ids_and_z_order() {
        let mut p = Placements::default();
        let mut a = pl(1, 1);
        a.placement_id = 7;
        a.z = 5;
        p.add(a);
        let mut b = a;
        b.line = 3;
        p.add(b);
        assert_eq!(p.list.len(), 1);
        assert_eq!(p.list[0].line, 3);
        let mut c = pl(0, 1);
        c.z = -1;
        p.add(c);
        assert_eq!(p.list[0].z, -1);
        p.delete(DeleteTarget::ZIndex(-1), 0);
        assert_eq!(p.list.len(), 1);
        p.delete(DeleteTarget::AtCell(1, 3), 0);
        assert!(p.is_empty());
    }
}
