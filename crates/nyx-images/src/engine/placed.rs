//! Where the images are, for whoever shows the text of the terminal somewhere
//! else: whole boxes of cells in any lines that are kept, where a frame has
//! pieces of what is in view. It only reads.

use std::ops::Range;

use super::draw::{placeholders, runs, virtual_of};
use super::*;
use crate::{Area, Held, Placed};

/// How far the sides of an image may be from their own proportion, as a share,
/// before it counts as stretched. Rounding to whole cells is no stretching.
const EVEN: f32 = 0.05;

/// Placeholder cells of one image that make a rectangle so far.
struct Block {
    uid: u64,
    /// Which virtual placement it is.
    of: usize,
    whole: Area,
    shown: Area,
}

impl Engine {
    /// The images in the lines `lines`, by their absolute numbers, in the order
    /// in which they are drawn. One that is not decoded yet is left out.
    pub(crate) fn placed(&self, term: &Terminal, lines: Range<u64>) -> Vec<Placed> {
        let store = &self.stores[term.is_alt_screen() as usize];
        let mut out = Vec::new();
        for p in term.placements() {
            let rows = u32::from(p.rows.max(1));
            if p.line >= lines.end || p.line + u64::from(rows) <= lines.start {
                continue;
            }
            let Some(meta) = store.metas.get(&p.placement_id) else {
                continue;
            };
            let Some(image) = store.images.get(&meta.image).filter(|i| i.uid == meta.uid) else {
                continue;
            };
            let Some(held) = image.held() else {
                continue;
            };
            let (line, col) = (p.line as i64, i64::from(p.col));
            let (above, below) = (u32::from(p.clip_top), u32::from(p.clip_bottom));
            let cols = u32::from(p.cols.max(1));
            let box_ = Area {
                line: line - i64::from(above),
                col,
                rows: above + rows + below,
                cols,
            };
            let [_, _, sw, sh] = meta.src;
            let (w, h) = (meta.w * self.cell.0 as f32, meta.h * self.cell.1 as f32);
            out.push(Placed {
                part: part(meta.src, image),
                held,
                whole: box_,
                shown: Area {
                    line,
                    col,
                    rows,
                    cols,
                },
                stretched: ((w * sh) / (h * sw) - 1.0).abs() > EVEN,
                z: meta.z,
            });
        }
        self.placed_by_cells(store, term, lines, &mut out);
        out.sort_by_key(|p| p.z);
        out
    }

    /// Those that placeholder cells show. Cells below each other that show the
    /// same columns of an image are one; what the program wrote over is left out.
    fn placed_by_cells(
        &self,
        store: &Store,
        term: &Terminal,
        lines: Range<u64>,
        out: &mut Vec<Placed>,
    ) {
        if store.virtuals.is_empty() {
            return;
        }
        let cell = (self.cell.0 as f32, self.cell.1 as f32);
        let mut blocks: Vec<Block> = Vec::new();
        // Those that end in the row above.
        let mut open: Vec<usize> = Vec::new();
        for abs in lines {
            let mut here = Vec::new();
            let cells = term.grid().row_abs(abs).map(placeholders);
            runs(&cells.unwrap_or_default(), |r| {
                let Some((of, v)) = virtual_of(store, &r) else {
                    return;
                };
                let Some(image) = store.images.get(&v.image).filter(|i| i.pixels.is_some()) else {
                    return;
                };
                let Some(fit) = placeholder::Fit::new(v.src, v.cols, v.rows, cell, MAX_CELLS)
                else {
                    return;
                };
                if r.row >= fit.rows || r.col >= fit.cols {
                    return;
                }
                let (line, col) = (abs as i64, r.screen_col as i64);
                let whole = Area {
                    line: line - i64::from(r.row),
                    col: col - i64::from(r.col),
                    rows: fit.rows,
                    cols: fit.cols,
                };
                let cols = r.len.min(fit.cols - r.col);
                let above = open.iter().copied().find(|&at| {
                    let b: &Block = &blocks[at];
                    (b.uid, b.of, b.whole, b.shown.col, b.shown.cols)
                        == (image.uid, of, whole, col, cols)
                });
                if let Some(at) = above {
                    blocks[at].shown.rows += 1;
                    here.push(at);
                    return;
                }
                here.push(blocks.len());
                let shown = Area {
                    line,
                    col,
                    rows: 1,
                    cols,
                };
                blocks.push(Block {
                    uid: image.uid,
                    of,
                    whole,
                    shown,
                });
            });
            open = here;
        }
        for b in blocks {
            let v = &store.virtuals[b.of];
            let Some(image) = store.images.get(&v.image) else {
                continue;
            };
            let Some(held) = image.held() else {
                continue;
            };
            out.push(Placed {
                part: part(v.src, image),
                held,
                whole: b.whole,
                shown: b.shown,
                stretched: false,
                z: v.z,
            });
        }
    }

    /// The images that a placement shows, or could, on both screens.
    pub(crate) fn held(&self, term: &Terminal) -> Vec<Held> {
        let on = &self.stores[term.is_alt_screen() as usize];
        // What the text took with it since the last command is not placed.
        let there: HashSet<u32> = term.placements().iter().map(|p| p.placement_id).collect();
        let of = |store: &Store| {
            let gone = |id: &u32| std::ptr::eq(store, on) && !there.contains(id);
            let metas = store.metas.iter().filter(|(id, _)| !gone(id));
            let virtuals = store.virtuals.iter().map(|v| v.image);
            let placed: HashSet<u32> = metas.map(|(_, m)| m.image).chain(virtuals).collect();
            let images = placed.iter().filter_map(|id| store.images.get(id));
            images.filter_map(Image::held).collect::<Vec<_>>()
        };
        self.stores.iter().flat_map(of).collect()
    }
}

impl Image {
    fn held(&self) -> Option<Held> {
        Some(Held {
            pixels: self.pixels.clone()?,
            word: self.word.clone(),
        })
    }
}

/// What `src` shows of `image`, or `None` for all of it.
fn part(src: [f32; 4], image: &Image) -> Option<[u32; 4]> {
    let part = src.map(|v| v as u32);
    (part != [0, 0, image.width, image.height]).then_some(part)
}
