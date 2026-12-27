//! Inline images for [`nyx_vt`]: the kitty graphics protocol (including
//! virtual placements shown by Unicode placeholder cells) and iTerm2's
//! `OSC 1337 ; File=` inline images.
//!
//! nyx-vt streams image payloads to a [`nyx_vt::GraphicsHandler`] and keeps
//! the placements anchored to its rows. This crate is that handler: it parses
//! the protocols, reads and decodes the data (PNG, JPEG, GIF, raw RGB/RGBA,
//! zlib), keeps decoded images within a memory budget, answers kitty
//! commands, and tells the renderer what to draw each frame.
//!
//! The host owns an [`Images`] next to its `Terminal`, behind the same lock:
//!
//! ```
//! use nyx_images::{Frame, Images};
//! use nyx_vt::{Config, Terminal};
//!
//! let mut term = Terminal::new(80, 24, Config::default());
//! term.set_cell_size_px(10, 20);
//! let images = Images::new();
//! images.attach(&mut term);
//!
//! // PTY output: through `Images::advance`, not `Terminal::advance`.
//! images.advance(&mut term, b"\x1b_Ga=q,i=1,s=1,v=1,f=24;AAAA\x1b\\");
//! // Replies (the terminal's own and the images') in order.
//! assert_eq!(images.take_replies(&mut term), b"\x1b_Gi=1;OK\x1b\\");
//!
//! // Each frame.
//! let mut frame = Frame::default();
//! images.frame(&term, &mut frame);
//! assert!(frame.draws.is_empty());
//! ```
//!
//! See the README for the full wiring guide.

use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use nyx_vt::{GraphicsCommand, GraphicsContext, GraphicsHandler, GraphicsProtocol, Terminal};

pub mod base64;
pub mod decode;
mod engine;
pub mod iterm;
pub mod kitty;
mod medium;
pub mod placeholder;

pub use decode::Pixels;
pub use engine::{BELOW_BACKGROUND, DEFAULT_BUDGET};
pub use placeholder::PLACEHOLDER;

use engine::Engine;

/// Called from the decoding thread when results are ready; the host then
/// calls [`Images::poll`] on its own thread, under the terminal lock.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Where an image is drawn relative to the terminal's own layers, from its
/// kitty z-index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Under cell backgrounds (z < [`BELOW_BACKGROUND`], that is -2^30).
    BelowBackground,
    /// Over backgrounds, under text (z < 0).
    BelowText,
    /// Over text (z >= 0).
    AboveText,
}

impl Layer {
    pub fn of(z: i32) -> Layer {
        if z < BELOW_BACKGROUND {
            Layer::BelowBackground
        } else if z < 0 {
            Layer::BelowText
        } else {
            Layer::AboveText
        }
    }
}

/// One image (or slice of one) to draw this frame.
#[derive(Debug, Clone)]
pub struct Draw {
    /// Unique for the lifetime of the process and new for every
    /// transmission (a retransmission under the same id gets a new one):
    /// the key for texture caches.
    pub uid: u64,
    /// The image's id in its protocol namespace (kitty `i=`, or the id the
    /// terminal assigned). Informational; use `uid` for caching.
    pub image_id: u32,
    /// Decoded pixels: premultiplied RGBA8, rows top to bottom.
    pub pixels: Arc<Pixels>,
    /// Source rectangle in image pixels: x, y, width, height.
    pub src: [f32; 4],
    /// Destination in cells relative to the viewport's top-left cell: left,
    /// top, width, height. Fractions carry the pixel offsets inside the
    /// first cell (`X=`, `Y=`) and sizes that are not whole cells; `top` is
    /// negative for an image that starts above the viewport.
    pub dst: [f32; 4],
    /// kitty z-index; draws are ordered by it.
    pub z: i32,
    pub layer: Layer,
}

/// What to draw for one terminal in one frame. Reuse it between frames to
/// keep its allocations.
#[derive(Debug, Default, Clone)]
pub struct Frame {
    /// Image draws in z order (lowest first).
    pub draws: Vec<Draw>,
    /// Viewport cells (row, column) holding a Unicode placeholder
    /// (U+10EEEE), row by row in column order. Their glyph and diacritics
    /// must not be drawn: the cell shows a slice of an image, or nothing.
    pub placeholders: Vec<(usize, usize)>,
}

impl Frame {
    /// Whether the glyph of viewport cell (`row`, `col`) is a placeholder
    /// that must not be drawn.
    pub fn hides(&self, row: usize, col: usize) -> bool {
        self.placeholders.binary_search(&(row, col)).is_ok()
    }
}

/// Cells of a terminal. `line` is an absolute line number; a box can begin above
/// the first line there ever was, and to the left of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub line: i64,
    pub col: i64,
    pub rows: u32,
    pub cols: u32,
}

/// An image that a terminal keeps, to be read without its lock.
#[derive(Debug, Clone)]
pub struct Held {
    pub pixels: Arc<Pixels>,
    word: Arc<OnceLock<String>>,
}

impl Held {
    /// What the host calls this image: `make` says so once, and it is kept for as
    /// long as the image is. For a name that takes a while to find, such as a hash.
    pub fn word(&self, make: impl FnOnce(&Pixels) -> String) -> &str {
        self.word.get_or_init(|| make(&self.pixels))
    }

    /// The same, if it was asked for before.
    pub fn known(&self) -> Option<&str> {
        self.word.get().map(String::as_str)
    }
}

/// An image where it is in the text. See [`Images::placed`].
#[derive(Debug, Clone)]
pub struct Placed {
    pub held: Held,
    /// The part of the image that is shown, in its pixels (x, y, width, height),
    /// or `None` for all of it.
    pub part: Option<[u32; 4]>,
    /// The cells that the whole of that would cover.
    pub whole: Area,
    /// Those of them where it shows. The others were scrolled away or written
    /// over, or are not among the lines that were asked for.
    pub shown: Area,
    /// It fills `whole`, whatever its proportions are. Else it keeps them.
    pub stretched: bool,
    pub z: i32,
}

/// The image store of one terminal, and the handle the host uses on it.
///
/// Cheap to clone (all clones share one store). Every method that takes the
/// terminal must be called with the terminal's lock held, like any other use
/// of the terminal.
#[derive(Clone)]
pub struct Images {
    engine: Arc<Mutex<Engine>>,
    /// An ESC ended the previous input: the next byte may finish a split.
    carry: Arc<Mutex<bool>>,
}

impl Default for Images {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for Images {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let e = self.lock();
        f.debug_struct("Images")
            .field("budget", &e.budget())
            .field("used", &e.used())
            .finish_non_exhaustive()
    }
}

impl Images {
    /// A store with the default budget ([`DEFAULT_BUDGET`], 320 MiB).
    pub fn new() -> Self {
        Self::with_budget(DEFAULT_BUDGET)
    }

    /// A store keeping at most `budget` bytes of decoded image data.
    pub fn with_budget(budget: usize) -> Self {
        Self {
            engine: Arc::new(Mutex::new(Engine::new(budget))),
            carry: Arc::new(Mutex::new(false)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Engine> {
        // A panic while holding the lock leaves the store usable: every
        // operation keeps it consistent before it can panic.
        self.engine.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The handler to install in the terminal. [`Images::attach`] does it.
    pub fn handler(&self) -> Box<dyn GraphicsHandler> {
        Box::new(Handler {
            engine: self.engine.clone(),
        })
    }

    /// Installs this store as `term`'s graphics handler.
    pub fn attach(&self, term: &mut Terminal) {
        term.set_graphics_handler(Some(self.handler()));
    }

    // ----- input and replies ------------------------------------------------

    /// Feeds PTY output to the terminal. Use this instead of
    /// `Terminal::advance`: the input is split after every ST, BEL and RIS, so
    /// that work needing the terminal's state is done right after the
    /// command that asked for it, and image replies keep their place among
    /// the terminal's own.
    pub fn advance(&self, term: &mut Terminal, bytes: &[u8]) {
        let mut carry = self.carry.lock().unwrap_or_else(|e| e.into_inner());
        let mut start = 0;
        let mut esc = *carry;
        let mut i = 0;
        while i < bytes.len() {
            if esc {
                esc = false;
                let b = bytes[i];
                if b == b'\\' || b == b'c' {
                    term.advance(&bytes[start..=i]);
                    start = i + 1;
                    self.after(term, b == b'c', false);
                }
                if b == 0x1b {
                    esc = true;
                }
                i += 1;
                continue;
            }
            match bytes[i..].iter().position(|&b| b == 0x1b || b == 0x07) {
                Some(n) if bytes[i + n] == 0x07 => {
                    // BEL ends OSC sequences (the usual end of iTerm2
                    // images); elsewhere the extra split does no harm.
                    i += n + 1;
                    term.advance(&bytes[start..i]);
                    start = i;
                    self.after(term, false, false);
                }
                Some(n) => {
                    i += n + 1;
                    esc = true;
                }
                None => break,
            }
        }
        if start < bytes.len() {
            term.advance(&bytes[start..]);
            // Work left by a command waits for the next ST, BEL or RIS, as
            // it would if this input had not stopped here. The input may
            // have stopped between the ESC and the `\` of the ST closing the
            // command (the parser ends the command on the ESC already): done
            // now, the work would run before the `\`. And a command closed by
            // an ESC that starts another sequence instead leaves its work
            // until the next split point, wherever the reads end.
            self.after(term, false, true);
        }
        *carry = esc;
    }

    /// Syncs the store after a piece of input; with `hold`, work left by
    /// the last command stays queued for the next sync.
    fn after(&self, term: &mut Terminal, reset: bool, hold: bool) {
        let inject = {
            let mut e = self.lock();
            if reset {
                e.reset();
            }
            e.sync(term, hold)
        };
        if let Some(bytes) = inject {
            term.advance(bytes);
            // The injected index can scroll a placement out of the history.
            self.lock().sync(term, false);
        }
    }

    /// Brings the store up to date with the terminal: placements the
    /// terminal dropped (scrolled out of history, cleared, lost in a
    /// reflow), screen switches, and work left by a command. [`advance`]
    /// does this itself; call it after feeding the terminal any other way
    /// and after `Terminal::resize`, `clear_history` and `set_scrollback`.
    ///
    /// [`advance`]: Images::advance
    pub fn sync(&self, term: &mut Terminal) {
        self.after(term, false, false);
    }

    /// Bytes to write to the PTY: the terminal's replies and the image
    /// replies, in the order of the commands that caused them. Use this
    /// instead of `Terminal::take_replies`. While a reply waits for a
    /// background decode, everything after it waits too.
    pub fn take_replies(&self, term: &mut Terminal) -> Vec<u8> {
        self.lock().take_replies(term)
    }

    /// Whether [`Images::take_replies`] has something to send now (or
    /// something is waiting for a decode).
    pub fn has_replies(&self, term: &Terminal) -> bool {
        term.has_replies() || self.lock().replies_waiting()
    }

    /// Takes images decoded in the background (call it when the waker
    /// fires), then send [`Images::take_replies`]. Returns true if anything
    /// changed; the terminal is then marked for a full redraw.
    pub fn poll(&self, term: &mut Terminal) -> bool {
        let changed = {
            let mut e = self.lock();
            let mut out = Vec::new();
            let changed = e.poll_into(&mut out);
            for cmd in out {
                term.apply_graphics(cmd);
            }
            changed
        };
        if changed {
            self.sync(term);
            term.mark_fully_damaged();
        }
        changed
    }

    /// Lets large images (over a million pixels) decode on a background
    /// thread; `waker` is called from that thread when results are ready
    /// for [`Images::poll`]. Without a waker everything decodes at once.
    pub fn set_waker(&self, waker: Option<Waker>) {
        // Called with no lock held, so that it may call into the store.
        let wake = self.lock().set_waker(waker);
        if let Some(wake) = wake {
            wake();
        }
    }

    // ----- settings -----------------------------------------------------------

    /// Cell size in pixels. Commands use the size the terminal reports
    /// (`Terminal::set_cell_size_px`); this sets it for drawing placeholder
    /// cells before the next command arrives, e.g. after a font change.
    pub fn set_cell_size(&self, width: u32, height: u32) {
        self.lock().set_cell_size(width, height);
    }

    // ----- state ------------------------------------------------------------

    /// Bytes of decoded image data held, including those reserved for
    /// decodes in flight.
    pub fn used(&self) -> usize {
        self.lock().used()
    }

    /// Images held, on both screens.
    pub fn image_count(&self) -> usize {
        self.lock().stores.iter().map(|s| s.images.len()).sum()
    }

    /// Placements (not virtual) of the active screen, as of the last sync.
    pub fn placement_count(&self) -> usize {
        self.lock().store().metas.len()
    }

    /// Virtual placements (`U=1`) of the active screen.
    pub fn virtual_count(&self) -> usize {
        self.lock().store().virtual_count()
    }

    /// Changes whenever an image is removed (deleted, replaced, evicted):
    /// a renderer then drops textures whose uid fails [`Images::has_uid`].
    pub fn removed_generation(&self) -> u64 {
        self.lock().removed
    }

    /// Whether an image with this uid still exists.
    pub fn has_uid(&self, uid: u64) -> bool {
        self.lock().has_uid(uid)
    }

    /// Decoded pixels of the image with this uid, once decoded.
    pub fn pixels(&self, uid: u64) -> Option<Arc<Pixels>> {
        self.lock().pixels(uid)
    }

    // ----- drawing ----------------------------------------------------------

    /// What to draw for `term`'s viewport (its display offset included):
    /// placements in view and the images shown by placeholder cells.
    pub fn frame(&self, term: &Terminal, out: &mut Frame) {
        self.lock().frame(term, out);
    }

    // ----- shown elsewhere --------------------------------------------------

    /// The images in the lines `lines` of `term`, by their absolute numbers (see
    /// [`Terminal::abs_line`]), also in the scrollback, and in the order in which
    /// they are drawn. Reading them changes nothing: neither what is drawn nor
    /// which image goes first when there is no room.
    pub fn placed(&self, term: &Terminal, lines: Range<u64>) -> Vec<Placed> {
        self.lock().placed(term, lines)
    }

    /// The images that have a placement of either kind, on both screens of `term`.
    pub fn held(&self, term: &Terminal) -> Vec<Held> {
        self.lock().held(term)
    }
}

/// The `GraphicsHandler` installed in the terminal; shares the store with
/// [`Images`].
struct Handler {
    engine: Arc<Mutex<Engine>>,
}

impl Handler {
    fn lock(&self) -> MutexGuard<'_, Engine> {
        self.engine.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl GraphicsHandler for Handler {
    fn begin(&mut self, protocol: GraphicsProtocol, ctx: &GraphicsContext) {
        self.lock().begin(protocol, ctx);
    }

    fn data(&mut self, chunk: &[u8]) {
        self.lock().data(chunk);
    }

    fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>) {
        self.lock().end(aborted, out);
    }
}
