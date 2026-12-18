//! Inline images: the seam between the terminal and the renderer.
//!
//! Decoding and placing images (kitty graphics, iTerm2 inline images, kitty
//! Unicode placeholders) is not wired in yet; it will come from a separate
//! crate built on `nyx_vt::GraphicsHandler`. Until then `Images` keeps no
//! state and reports no draws, and the renderer's image path (textures,
//! layered quads, placeholder cells drawn blank) runs with an empty list.
//!
//! What the image crate has to provide, all through this file:
//!
//! - `Images::new`: per-pane state with a memory budget in bytes (the
//!   `image_memory` setting) and a waker to call from a background decoder;
//!   the waker makes the UI call `Images::poll`.
//! - `Images::attach`: install its `nyx_vt::GraphicsHandler` with
//!   `Terminal::set_graphics_handler`. Called once, when the pane is created.
//! - `Images::poll`: apply decodes that finished in the background; returns
//!   whether the pane needs a redraw.
//! - `Images::draws`: the images in the viewport, as `ImageDraw`s (the same
//!   information the old engine's `Term::image_draws` returned). Placements
//!   come from `Terminal::visible_placements`; images shown through
//!   `PLACEHOLDER` cells are found in the rows.
//! - `Images::removed_generation` / `Images::has_uid`: when the first
//!   changes, the renderer drops textures whose uid is no longer known.
//!
//! The renderer uploads `ImageDraw::pixels` to a texture the first time it
//! sees a uid (`render.rs`, `ImageTexture::new`, called from `add_images`)
//! and keeps it until the uid is removed or the texture budget is exceeded.
//! All of these are called with the pane's terminal lock held, on the UI
//! thread, so they must be quick.

use std::sync::Arc;

use nyx_vt::Terminal;

/// Character of kitty's Unicode placeholder cells. The renderer draws such
/// cells without their glyph; the image covers them.
pub const PLACEHOLDER: char = '\u{10EEEE}';

/// Images with a z-index below this are drawn under cell backgrounds (kitty
/// protocol); other negative ones over backgrounds but under text.
pub const BELOW_BACKGROUND: i32 = i32::MIN / 2;

/// Called from any thread when background work for a pane finished.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Decoded RGBA pixels, 8 bits per channel, rows top to bottom.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// One image to draw in a pane.
pub struct ImageDraw {
    /// Unique for the lifetime of the process; new for every transmission.
    /// The renderer keys its textures by it.
    pub uid: u64,
    pub pixels: Arc<Pixels>,
    /// Source rectangle in image pixels: x, y, width, height.
    pub src: [f32; 4],
    /// Destination in cells relative to the viewport's top-left cell: left,
    /// top, width, height (fractions and negative positions allowed).
    pub dst: [f32; 4],
    /// Stacking order; see `BELOW_BACKGROUND`.
    pub z: i32,
}

/// Image state of one pane. Lives next to the terminal, under its lock.
pub struct Images {
    _private: (),
}

impl Images {
    pub fn new(budget_bytes: usize, wake: Waker) -> Self {
        let _ = (budget_bytes, wake);
        Self { _private: () }
    }

    /// Hooks into a newly created terminal.
    pub fn attach(&mut self, term: &mut Terminal) {
        let _ = term;
    }

    /// Applies finished background work; true if the pane should redraw.
    pub fn poll(&mut self, term: &mut Terminal) -> bool {
        let _ = term;
        false
    }

    /// Appends the images in `term`'s viewport to `out`.
    pub fn draws(&self, term: &Terminal, out: &mut Vec<ImageDraw>) {
        let _ = (term, out);
    }

    /// Changes whenever images are removed.
    pub fn removed_generation(&self) -> u64 {
        0
    }

    /// Whether the image with this uid still exists.
    pub fn has_uid(&self, uid: u64) -> bool {
        let _ = uid;
        false
    }
}
