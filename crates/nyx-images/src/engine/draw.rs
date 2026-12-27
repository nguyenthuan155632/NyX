use super::*;

impl Engine {
    // ----- drawing ----------------------------------------------------------

    /// Fills `frame` for the terminal's viewport.
    pub(crate) fn frame(&mut self, term: &Terminal, frame: &mut Frame) {
        frame.draws.clear();
        frame.placeholders.clear();
        // The renderer may look before the next sync noticed a switch.
        let alt = term.is_alt_screen();
        let store = &mut self.stores[alt as usize];
        // What is in view now decides what eviction keeps longest.
        for meta in store.metas.values_mut() {
            meta.on_screen = false;
        }
        for (row, p) in term.visible_placements() {
            let Some(meta) = store.metas.get_mut(&p.placement_id) else {
                continue;
            };
            if meta.image != p.image_id {
                continue;
            }
            meta.on_screen = true;
            let Some(image) = store.images.get(&meta.image) else {
                continue;
            };
            let Some(pixels) = &image.pixels else {
                continue;
            };
            if image.uid != meta.uid {
                continue;
            }
            let Some((src, top, height)) = clipped(meta, p) else {
                continue;
            };
            frame.draws.push(Draw {
                uid: image.uid,
                image_id: image.id,
                pixels: pixels.clone(),
                src,
                dst: [p.col as f32 + meta.x_off, row as f32 + top, meta.w, height],
                z: meta.z,
                layer: Layer::of(meta.z),
            });
        }
        let store = &self.stores[alt as usize];
        let cell = (self.cell.0 as f32, self.cell.1 as f32);
        for y in 0..term.lines() {
            let cells = placeholders(term.viewport_row(y));
            if cells.is_empty() {
                continue;
            }
            frame.placeholders.extend(cells.iter().map(|c| (y, c.col)));
            placeholder_row(store, cell, y, &cells, &mut frame.draws);
        }
        frame.draws.sort_by_key(|d| d.z);
    }
}

/// The part of a placement still shown after scrolling cut rows off it:
/// source rectangle, then top (from the placement's first shown row) and
/// height of the destination, in cells. `None` when the image lies wholly
/// in the rows cut off (it may not fill its box).
fn clipped(meta: &Meta, p: &nyx_vt::Placement) -> Option<([f32; 4], f32, f32)> {
    if p.clip_top == 0 && p.clip_bottom == 0 {
        return Some((meta.src, meta.y_off, meta.h));
    }
    // In cells from the top of the box as placed.
    let shown_top = p.clip_top as f32;
    let shown_bottom = shown_top + p.rows.max(1) as f32;
    let top = meta.y_off.max(shown_top);
    let bottom = (meta.y_off + meta.h).min(shown_bottom);
    if bottom <= top || meta.h <= 0.0 {
        return None;
    }
    let [sx, sy, sw, sh] = meta.src;
    let scale = sh / meta.h;
    let src = [
        sx,
        sy + (top - meta.y_off) * scale,
        sw,
        (bottom - top) * scale,
    ];
    Some((src, top - shown_top, bottom - top))
}

/// Draws for the Unicode placeholder cells of viewport row `row`, given in
/// column order. Consecutive cells showing consecutive columns of the same
/// image row become one draw.
fn placeholder_row(
    store: &Store,
    cell: (f32, f32),
    row: usize,
    cells: &[placeholder::Cell<'_>],
    out: &mut Vec<Draw>,
) {
    if store.virtuals.is_empty() {
        return;
    }
    runs(cells, |r| placeholder_draw(store, cell, row, &r, out));
}

/// The placeholder cells of `row`, in column order.
pub(super) fn placeholders(row: &nyx_vt::Row) -> Vec<placeholder::Cell<'_>> {
    let cells = row.cells().iter().enumerate();
    cells
        .filter(|(_, c)| c.ch == placeholder::PLACEHOLDER)
        .map(|(col, c)| placeholder::Cell {
            col,
            fg: placeholder::color_id(c.fg),
            underline: row
                .extra(c)
                .and_then(|e| e.underline_color)
                .map_or(0, placeholder::color_id),
            marks: row.zerowidth(col),
        })
        .collect()
}

/// Tells `each` the runs of `cells`, the placeholder cells of one row in
/// column order.
pub(super) fn runs(cells: &[placeholder::Cell<'_>], mut each: impl FnMut(Run)) {
    // The placeholder directly to the left: column, colours, position.
    let mut left: Option<(usize, u32, u32, placeholder::Position)> = None;
    let mut run: Option<Run> = None;
    for cell_ in cells {
        let adjacent = left
            .filter(|l| l.0.checked_add(1) == Some(cell_.col))
            .map(|l| (l.1, l.2, l.3));
        let pos = placeholder::infer(cell_, adjacent);
        left = Some((cell_.col, cell_.fg, cell_.underline, pos));
        let image = placeholder::image_id(cell_.fg, pos.msb);
        if let Some(r) = &mut run
            && Some(r.image) == image
            && r.placement == cell_.underline
            && r.row == pos.row
            && r.screen_col + r.len as usize == cell_.col
            && r.col.checked_add(r.len) == Some(pos.col)
        {
            r.len += 1;
            continue;
        }
        if let Some(r) = run.take() {
            each(r);
        }
        run = image.map(|image| Run {
            image,
            placement: cell_.underline,
            row: pos.row,
            col: pos.col,
            screen_col: cell_.col,
            len: 1,
        });
    }
    if let Some(r) = run {
        each(r);
    }
}

/// The virtual placement that shows `r`, with its place in the list.
/// Placement 0 means any virtual placement of the image; the latest wins.
pub(super) fn virtual_of<'a>(store: &'a Store, r: &Run) -> Option<(usize, &'a Virtual)> {
    let mut newest = store.virtuals.iter().enumerate().rev();
    newest.find(|(_, v)| v.image == r.image && (r.placement == 0 || v.id == r.placement))
}

fn placeholder_draw(store: &Store, cell: (f32, f32), row: usize, r: &Run, out: &mut Vec<Draw>) {
    let Some((_, v)) = virtual_of(store, r) else {
        return;
    };
    let Some(image) = store.images.get(&v.image) else {
        return;
    };
    let Some(pixels) = &image.pixels else {
        return;
    };
    let Some(fit) = placeholder::Fit::new(v.src, v.cols, v.rows, cell, MAX_CELLS) else {
        return;
    };
    let Some((src, dst)) = fit.slice(r.row, r.col, r.len) else {
        return;
    };
    out.push(Draw {
        uid: image.uid,
        image_id: image.id,
        pixels: pixels.clone(),
        src,
        dst: [
            r.screen_col as f32 + dst[0],
            row as f32 + dst[1],
            dst[2],
            dst[3],
        ],
        z: v.z,
        layer: Layer::of(v.z),
    });
}

/// Consecutive placeholder cells showing consecutive columns of one image
/// row.
pub(super) struct Run {
    pub(super) image: u32,
    pub(super) placement: u32,
    /// Image row and first image column, in cells of the placement box.
    pub(super) row: u32,
    pub(super) col: u32,
    pub(super) screen_col: usize,
    pub(super) len: u32,
}
