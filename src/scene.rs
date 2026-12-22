//! Shared drawing vocabulary. `ui.rs` produces these primitives, `main.rs`
//! assembles a `Scene`, `render.rs` draws it. All coordinates and sizes are
//! physical pixels with the origin at the window's top-left.

use crate::config::Theme;
use crate::render::CellMetrics;
use crate::terminal::SharedTerm;

/// sRGB color with straight (not premultiplied) alpha, each 0.0..=1.0.
pub type Rgba = [f32; 4];

pub const fn rgb(hex: u32, alpha: f32) -> Rgba {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        alpha,
    ]
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn inset(&self, d: f32) -> Self {
        Self::new(self.x + d, self.y + d, (self.w - 2.0 * d).max(0.0), (self.h - 2.0 * d).max(0.0))
    }
}

/// Filled, optionally rounded and bordered rectangle. Alpha-blended.
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub rect: Rect,
    /// Corner radius; 0 for square corners.
    pub radius: f32,
    pub fill: Rgba,
    /// Border drawn inside the rect; ignored when `border_width` is 0.
    pub border: Rgba,
    pub border_width: f32,
}

impl Quad {
    pub fn fill(rect: Rect, radius: f32, fill: Rgba) -> Self {
        Self { rect, radius, fill, border: [0.0; 4], border_width: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    /// Interface font (Inter if installed, else the system UI font), weight 400.
    Ui,
    /// Interface font, weight 500-600.
    UiMedium,
    /// Interface font, weight 700.
    UiBold,
    /// The configured terminal font.
    Mono,
    /// The configured terminal font, bold.
    MonoBold,
}

/// One line of interface text.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// Left edge.
    pub x: f32,
    /// Vertical centre of the line.
    pub y: f32,
    pub text: String,
    pub font: Font,
    /// Font size in physical pixels.
    pub size: f32,
    pub color: Rgba,
    /// Text past this width is clipped.
    pub max_width: Option<f32>,
}

/// The NyX mark pressed into the background behind the panes, drawn as
/// one picture at its natural size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Watermark {
    /// Centre of the letters' ink.
    pub x: f32,
    pub y: f32,
    pub text: &'static str,
    /// Font size in physical pixels, a whole number; the letters are bold.
    pub size: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Quad(Quad),
    Label(Label),
}

/// Measures interface text so `ui.rs` can lay it out. Implemented by `render::Gpu`.
pub trait Measure {
    /// Width in physical pixels of `text` at `size`.
    fn text_width(&mut self, text: &str, font: Font, size: f32) -> f32;
}

/// A measure for tests: every character 0.6 of the size wide.
#[cfg(test)]
pub struct FakeMeasure;

#[cfg(test)]
impl Measure for FakeMeasure {
    fn text_width(&mut self, text: &str, _font: Font, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.6
    }
}

/// One terminal pane to draw.
pub struct PaneView<'a> {
    /// Stable id of the pane, used as the key of the renderer's row cache.
    pub id: u64,
    pub term: &'a SharedTerm,
    /// Area for the grid; the renderer draws cells from its top-left corner.
    pub rect: Rect,
    /// The pane's whole area: the grid, its padding and the strip the grid
    /// leaves over. A default background the program set (OSC 11) fills it.
    pub area: Rect,
    /// Unfocused panes draw a hollow cursor.
    pub focused: bool,
    /// IME composition text shown at the cursor; empty when not composing.
    pub preedit: &'a str,
    /// First and last cell of a link to underline (Cmd held over it).
    pub link: Option<(nyx_vt::Point, nyx_vt::Point)>,
    /// Search matches to highlight behind the text.
    pub find: Option<&'a crate::find::Highlights>,
}

/// Everything in one frame. Draw order:
/// 1. clear the whole surface to `clear` (its alpha is the glass fill);
/// 2. the `watermark`, then `under` quads, then terminal cell backgrounds,
///    cursors and decorations;
/// 3. `under` labels and terminal text;
/// 4. IME compositions (`PaneView::preedit`), above every pane's text;
/// 5. `over` quads; 6. `over` labels.
///
/// Cells whose background equals the terminal's default background draw
/// nothing. While that is the theme background the glass shows through; a
/// default background the program changed fills the pane's `area` instead.
pub struct Scene<'a> {
    pub clear: Rgba,
    /// Drawn behind the `under` quads and all the panes show, over only the
    /// default backgrounds programs set.
    pub watermark: Option<Watermark>,
    pub under: &'a [Prim],
    pub panes: Vec<PaneView<'a>>,
    pub over: &'a [Prim],
    pub theme: &'a Theme,
    pub font_family: &'a str,
    /// Draw the font's ligatures.
    pub ligatures: bool,
    pub metrics: CellMetrics,
}

/// What a frame cost on the CPU, shown in the status bar.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameStats {
    /// Building and encoding the frame, without time blocked on the surface.
    pub cpu: std::time::Duration,
    /// False when the frame was skipped (occluded, surface lost).
    pub presented: bool,
    /// A pane kept its previous frame because the program is in the middle
    /// of a synchronized update; draw again by this time at the latest.
    pub sync_deadline: Option<std::time::Instant>,
}
