//! The image store and the protocol logic behind the handler.
//!
//! nyx-vt owns *where* placements are (one list per screen, anchored to
//! absolute lines, moved by scrolling, reflow and clears). This module owns
//! *what* they show: decoded images, and for each placement it made the
//! source rectangle, size and offsets, keyed by a placement id that is unique
//! to this store. It talks to the terminal only through `GraphicsCommand`s,
//! and catches up with what the terminal did on its own (placements scrolled
//! out of history, cleared, reflowed) in [`Engine::reconcile`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use nyx_vt::{DeleteTarget, GraphicsCommand, GraphicsContext, GraphicsProtocol, Terminal};

use crate::base64;
use crate::decode::{self, Format, Pixels};
use crate::iterm;
use crate::kitty::Command;
use crate::medium;
use crate::placeholder;
use crate::{Draw, Frame, Layer, Waker};

mod draw;
mod images;
mod iterm_file;
mod place;
mod placed;
mod transmit;

use images::reply_text;
use transmit::Ready;

/// Default budget for decoded image data per terminal, as in kitty.
pub const DEFAULT_BUDGET: usize = 320 << 20;
/// z-index below which images go under cell backgrounds too.
pub const BELOW_BACKGROUND: i32 = i32::MIN / 2;

/// Control data longer than this is malformed.
const MAX_CONTROL: usize = 4096;
/// Images and placements kept per screen (virtual placements counted
/// separately).
pub(crate) const MAX_IMAGES: usize = 4096;
pub(crate) const MAX_PLACEMENTS: usize = 4096;
/// Largest placement in cells, in either direction.
pub(crate) const MAX_CELLS: u32 = 1000;
/// Images with more pixels than this decode on the worker thread.
const ASYNC_PIXELS: u64 = 1 << 20;
/// Largest iTerm2 file accepted, decoded (also bounded by the budget).
const MAX_ITERM_FILE: usize = 64 << 20;
/// Tallest iTerm2 image, in rows, when its height is left to the image.
const ITERM_MAX_ROWS: u32 = 255;
/// Cell size assumed until the terminal or the host gives one.
const DEFAULT_CELL: (u32, u32) = (10, 20);

static NEXT_UID: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Image {
    /// Client id (`i=`), or an internal one when `client` is false. This is
    /// also the image id of the image's placements in nyx-vt.
    pub(crate) id: u32,
    pub(crate) client: bool,
    pub(crate) number: u32,
    /// Unique for the lifetime of the process; new for every transmission.
    pub(crate) uid: u64,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Option<Arc<Pixels>>,
    /// Decode job in flight; 0 when none.
    job: u64,
    /// Set to stop that job if the image goes before it is decoded.
    cancel: Option<Arc<AtomicBool>>,
    bytes: usize,
    used: u64,
    /// See [`Held::word`](crate::Held::word).
    word: Arc<OnceLock<String>>,
}

/// What a placement made here shows; nyx-vt has its position.
#[derive(Debug, Clone)]
pub(crate) struct Meta {
    pub(crate) image: u32,
    /// The image's uid when placed: a retransmission under the same id
    /// does not inherit placements.
    uid: u64,
    /// `p=` as the client gave it (0 for none).
    client_pid: u32,
    src: [f32; 4],
    /// Offset in the first cell and size, in cells.
    x_off: f32,
    y_off: f32,
    w: f32,
    h: f32,
    z: i32,
    /// Creation order, for dropping the oldest at the limit.
    tick: u64,
    /// Intersected the screen when last looked at.
    on_screen: bool,
}

/// A placement made with `U=1`: never drawn by itself, it says how Unicode
/// placeholder cells show the image. It has no position on screen, so
/// scrolling and clearing leave it alone, and nyx-vt never sees it.
#[derive(Debug, Clone)]
struct Virtual {
    image: u32,
    id: u32,
    /// Size in cells as given; 0 when left to the image size.
    cols: u32,
    rows: u32,
    src: [f32; 4],
    z: i32,
}

/// Images and placements of one screen. Kitty keeps the screens apart: an
/// id on the alternate screen is not the same image as on the main one.
#[derive(Default)]
pub(crate) struct Store {
    pub(crate) images: HashMap<u32, Image>,
    /// Placements by the placement id given to nyx-vt.
    pub(crate) metas: HashMap<u32, Meta>,
    virtuals: Vec<Virtual>,
    next_internal: u32,
}

impl Store {
    fn internal_id(&mut self) -> u32 {
        loop {
            self.next_internal = self.next_internal.wrapping_add(1) | (1 << 31);
            if !self.images.contains_key(&self.next_internal) {
                return self.next_internal;
            }
        }
    }

    fn by_number(&self, number: u32) -> Option<u32> {
        self.images
            .values()
            .filter(|i| i.number == number)
            .max_by_key(|i| i.uid)
            .map(|i| i.id)
    }

    /// Whether image `id` has a placement of either kind.
    fn is_placed(&self, id: u32) -> bool {
        self.metas.values().any(|p| p.image == id) || self.virtuals.iter().any(|v| v.image == id)
    }

    pub(crate) fn virtual_count(&self) -> usize {
        self.virtuals.len()
    }
}

/// A reply in the ordered queue.
enum Slot {
    Ready(Vec<u8>),
    /// Waits for decode `job`.
    Pending {
        job: u64,
        keys: String,
        quiet: u32,
    },
}

struct Job {
    id: u64,
    format: Format,
    data: Vec<u8>,
    /// Set when the image went away: the job is skipped.
    cancel: Arc<AtomicBool>,
}

/// Reply to a transmission whose image went before its decode finished.
const CANCELLED: &str = "ECANCELED:image removed before it was decoded";

struct Worker {
    jobs: Sender<Job>,
    done: Receiver<(u64, Result<Pixels, String>)>,
    /// The waker the thread calls after each decode. Changing it keeps the
    /// thread and the jobs it has queued.
    waker: Arc<Mutex<Option<Waker>>>,
}

impl Worker {
    fn spawn(waker: Waker) -> Option<Self> {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (done_tx, done) = mpsc::channel();
        let shared = Arc::new(Mutex::new(Some(waker)));
        let current = shared.clone();
        std::thread::Builder::new()
            .name("image decoder".into())
            .spawn(move || {
                // Ends when the store (and with it `jobs`) is dropped.
                while let Ok(job) = job_rx.recv() {
                    if job.cancel.load(Ordering::Relaxed) {
                        continue;
                    }
                    let result = decode::decode(job.format, &job.data);
                    drop(job.data);
                    if done_tx.send((job.id, result)).is_err() {
                        break;
                    }
                    // Called outside the lock, so that a waker may set
                    // another one.
                    let waker = current.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(waker) = waker {
                        waker();
                    }
                }
            })
            .ok()?;
        Some(Self {
            jobs,
            done,
            waker: shared,
        })
    }

    fn set_waker(&self, waker: Option<Waker>) {
        *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = waker;
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
enum ApcMode {
    #[default]
    Ignore,
    Control,
    Payload,
}

/// Parse state of the kitty command being received.
#[derive(Default)]
struct Apc {
    mode: ApcMode,
    control: Vec<u8>,
    cmd: Option<Result<Command, String>>,
    /// The payload goes to `Engine::loading`.
    to_loading: bool,
    /// This command continues the transmission in `Engine::loading`.
    continuation: bool,
    /// Small decoded payload (file names) when not loading.
    payload: Vec<u8>,
    b64: base64::Decoder,
    overflow: bool,
}

/// A direct transmission spread over several commands.
struct Loading {
    cmd: Command,
    data: Vec<u8>,
    b64: base64::Decoder,
    error: Option<String>,
}

/// Parse state of an iTerm2 `File=` payload.
#[derive(Default)]
enum Iterm {
    #[default]
    Ignore,
    /// Collecting `File=<args>` up to the colon.
    Args(Vec<u8>),
    Data {
        args: iterm::Args,
        data: Vec<u8>,
        b64: base64::Decoder,
        limit: usize,
    },
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Stream {
    #[default]
    None,
    Kitty,
    Iterm,
}

/// Cursor and screen geometry when the current payload started.
#[derive(Debug, Clone, Copy)]
struct Ctx {
    col: usize,
    line: usize,
    cols: usize,
    lines: usize,
}

/// Work that needs to see the terminal, done by [`Engine::sync`] right
/// after the command (the host splits its input after every ST, so nothing
/// else happens in between).
#[derive(Debug, Clone, Copy)]
enum Deferred {
    /// `d=q`: placements covering a cell (column, screen line) with a
    /// z-index; nyx-vt has no delete target for both at once.
    AtCellZ { col: i64, line: i64, z: i32 },
    /// After a positional delete with an uppercase letter: free images that
    /// lost their last placement.
    FreeUnplaced,
    /// Kitty moves the cursor to the start of the next line when an image
    /// reaches the right edge; nyx-vt leaves it at the edge with a pending
    /// wrap. Finished here if the cursor is still where the placement left
    /// it: `rows` below screen line `start`, as far as the scroll region
    /// lets it go.
    WrapCursor { start: usize, rows: usize },
}

pub(crate) struct Engine {
    pub(crate) stores: [Store; 2],
    /// The alternate screen is active (as far as the store knows).
    pub(crate) alt: bool,
    /// The terminal's count of alternate screen clears, as last seen.
    alt_clears: u64,
    budget: usize,
    used: usize,
    tick: u64,
    pub(crate) cell: (u32, u32),
    ctx: Ctx,
    stream: Stream,
    apc: Apc,
    loading: Option<Loading>,
    /// A transmission set aside while a query that arrived between its
    /// chunks is received; it goes on once the query is answered.
    held: Option<Loading>,
    iterm: Iterm,
    /// Replies in order; empty unless something waits for a decode.
    queue: VecDeque<Slot>,
    /// Pending replies of the command that just ended; they go behind the
    /// terminal's replies collected so far.
    fresh: Vec<Slot>,
    waker: Option<Waker>,
    worker: Option<Worker>,
    next_job: u64,
    next_pid: u32,
    deferred: Vec<Deferred>,
    /// The terminal may hold placements the store does not know about (or
    /// the other way round): look before trusting the counts.
    stale: bool,
    /// Bumped whenever an image goes away, so renderers can drop textures.
    pub(crate) removed: u64,
}

impl Engine {
    pub(crate) fn new(budget: usize) -> Self {
        Self {
            stores: Default::default(),
            alt: false,
            alt_clears: 0,
            budget,
            used: 0,
            tick: 0,
            cell: DEFAULT_CELL,
            ctx: Ctx {
                col: 0,
                line: 0,
                cols: 80,
                lines: 24,
            },
            stream: Stream::None,
            apc: Apc::default(),
            loading: None,
            held: None,
            iterm: Iterm::default(),
            queue: VecDeque::new(),
            fresh: Vec::new(),
            waker: None,
            worker: None,
            next_job: 0,
            next_pid: 0,
            deferred: Vec::new(),
            stale: false,
            removed: 0,
        }
    }

    // ----- settings and counters -----------------------------------------

    pub(crate) fn budget(&self) -> usize {
        self.budget
    }

    pub(crate) fn used(&self) -> usize {
        self.used
    }

    /// Returns the new waker when it should be called once, outside every
    /// lock: a decode is queued, running or finished but not yet polled.
    /// One that finished while no waker was set woke no one, and the thread
    /// wakes only when a decode ends.
    #[must_use]
    pub(crate) fn set_waker(&mut self, waker: Option<Waker>) -> Option<Waker> {
        // The decoder thread keeps running: decodes already queued finish
        // and wake the new waker, and their replies are not held back.
        if let Some(worker) = &self.worker {
            worker.set_waker(waker.clone());
        }
        self.waker = waker;
        let waiting = self.worker.is_some()
            && self
                .stores
                .iter()
                .any(|s| s.images.values().any(|i| i.job != 0));
        if waiting { self.waker.clone() } else { None }
    }

    pub(crate) fn set_cell_size(&mut self, width: u32, height: u32) {
        self.cell = (width.max(1), height.max(1));
    }

    pub(crate) fn store(&self) -> &Store {
        &self.stores[self.alt as usize]
    }

    fn store_mut(&mut self) -> &mut Store {
        &mut self.stores[self.alt as usize]
    }

    pub(crate) fn has_uid(&self, uid: u64) -> bool {
        self.stores
            .iter()
            .any(|s| s.images.values().any(|i| i.uid == uid))
    }

    pub(crate) fn pixels(&self, uid: u64) -> Option<Arc<Pixels>> {
        self.stores
            .iter()
            .flat_map(|s| s.images.values())
            .find(|i| i.uid == uid)
            .and_then(|i| i.pixels.clone())
    }

    // ----- screens --------------------------------------------------------

    /// The terminal is on the alternate screen (`true`) or the main one, and
    /// has cleared the alternate screen `clears` times.
    fn set_alt(&mut self, alt: bool, clears: u64) {
        if clears != self.alt_clears {
            // The terminal cleared the alternate screen (on entering it with
            // mode 1049, leaving it with 1047, maybe both since the last
            // look): its images went with the text. Mode 47 keeps both.
            self.alt_clears = clears;
            self.clear_store(true);
            self.stale = true;
        }
        if alt != self.alt {
            self.stale = true;
        }
        self.alt = alt;
    }

    /// Full reset (RIS).
    pub(crate) fn reset(&mut self) {
        self.clear_store(false);
        self.clear_store(true);
        self.alt = false;
        self.loading = None;
        self.held = None;
        self.apc = Apc::default();
        self.iterm = Iterm::default();
        self.stream = Stream::None;
        self.deferred.clear();
        self.stale = true;
    }

    fn clear_store(&mut self, alt: bool) {
        let store = &mut self.stores[alt as usize];
        let freed: usize = store.images.values().map(|i| i.bytes).sum();
        if !store.images.is_empty() {
            self.removed += 1;
        }
        let images: Vec<Image> = store.images.drain().map(|(_, i)| i).collect();
        store.metas.clear();
        store.virtuals.clear();
        self.used -= freed;
        for image in &images {
            self.cancel_decode(image);
        }
    }

    /// Stops the decode of an image that is going away, and answers the
    /// reply waiting for it now rather than after a decode nobody needs.
    fn cancel_decode(&mut self, image: &Image) {
        if image.job == 0 {
            return;
        }
        if let Some(cancel) = &image.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.resolve(image.job, &Err(CANCELLED.to_string()));
    }

    /// Turns the replies waiting for decode `job` into their final text.
    fn resolve(&mut self, job: u64, result: &Result<(), String>) {
        for slot in self.queue.iter_mut().chain(self.fresh.iter_mut()) {
            if let Slot::Pending {
                job: j,
                keys,
                quiet,
            } = slot
                && *j == job
            {
                *slot = Slot::Ready(
                    reply_text(keys, *quiet, result)
                        .map(String::into_bytes)
                        .unwrap_or_default(),
                );
            }
        }
    }

    // ----- terminal hookup --------------------------------------------------

    pub(crate) fn begin(&mut self, protocol: GraphicsProtocol, ctx: &GraphicsContext) {
        self.set_alt(ctx.alt_screen, ctx.alt_screen_clears);
        if ctx.cell_px.0 > 0 && ctx.cell_px.1 > 0 {
            self.cell = (ctx.cell_px.0 as u32, ctx.cell_px.1 as u32);
        }
        self.ctx = Ctx {
            col: ctx.cursor.0,
            line: ctx.cursor.1,
            cols: ctx.cols.max(1),
            lines: ctx.lines.max(1),
        };
        match protocol {
            GraphicsProtocol::Kitty => {
                self.stream = Stream::Kitty;
                self.apc = Apc {
                    mode: ApcMode::Control,
                    ..Apc::default()
                };
            }
            GraphicsProtocol::Iterm2 => {
                self.stream = Stream::Iterm;
                self.iterm = Iterm::Args(Vec::new());
            }
            // Not implemented: the payload is ignored.
            GraphicsProtocol::Sixel => self.stream = Stream::None,
        }
    }

    pub(crate) fn data(&mut self, chunk: &[u8]) {
        match self.stream {
            Stream::Kitty => self.apc_put(chunk),
            Stream::Iterm => self.iterm_put(chunk),
            Stream::None => {}
        }
    }

    pub(crate) fn end(&mut self, aborted: bool, out: &mut Vec<GraphicsCommand>) {
        match std::mem::take(&mut self.stream) {
            Stream::Kitty => self.apc_end(!aborted, out),
            Stream::Iterm => {
                let state = std::mem::take(&mut self.iterm);
                if !aborted {
                    self.iterm_end(state, out);
                }
            }
            Stream::None => {}
        }
    }

    /// Catches up with the terminal: screen switches, placements it dropped
    /// on its own, work that needed its state, replies waiting for decodes.
    /// Run by the host after every piece of input that ended a command.
    /// With `hold` the work left by commands stays queued: the input may
    /// have stopped in the middle of the ST that closed the last one.
    pub(crate) fn sync(&mut self, term: &mut Terminal, hold: bool) -> Option<&'static [u8]> {
        let mut out = Vec::new();
        self.set_alt(term.is_alt_screen(), term.alt_screen_clears());
        self.poll_into(&mut out);
        let mut free = false;
        let mut inject = None;
        let deferred = if hold {
            Vec::new()
        } else {
            std::mem::take(&mut self.deferred)
        };
        for d in deferred {
            match d {
                Deferred::AtCellZ { col, line, z } => {
                    let top = term.abs_line(0) as i64;
                    for p in term.placements() {
                        let Some(meta) = self.store().metas.get(&p.placement_id) else {
                            continue;
                        };
                        let row = p.line as i64 - top;
                        let covers = col >= p.col as i64
                            && col < p.col as i64 + p.cols.max(1) as i64
                            && line >= row
                            && line < row + p.rows.max(1) as i64;
                        if covers && meta.z == z {
                            out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                                image_id: p.image_id,
                                placement_id: p.placement_id,
                            }));
                        }
                    }
                    self.stale = true;
                }
                Deferred::FreeUnplaced => free = true,
                Deferred::WrapCursor { start, rows } => {
                    // The placement moved the cursor down by index, which
                    // stops at the region's bottom margin when it started
                    // above it, otherwise at the screen's last line.
                    let region = term.scroll_region();
                    let last = if start < region.end {
                        region.end - 1
                    } else {
                        term.lines() - 1
                    };
                    let line = (start + rows - 1).min(last);
                    let c = term.cursor();
                    if c.pending_wrap && c.col + 1 == term.cols() && c.line == line {
                        // Carriage return, then line feed (an index,
                        // scrolling if needed; with LNM set it returns the
                        // carriage again, which changes nothing). Only C0
                        // controls: the parser runs them inside an escape
                        // or CSI sequence without leaving it, so this is
                        // safe when the input ended on the ESC of the ST
                        // that closed the command and its `\` comes in the
                        // next read. An ESC here would replace that one
                        // and turn the `\` into text.
                        inject = Some(&b"\r\n"[..]);
                    }
                }
            }
        }
        for cmd in out.drain(..) {
            term.apply_graphics(cmd);
        }
        self.reconcile(term, &mut out, free);
        for cmd in out.drain(..) {
            term.apply_graphics(cmd);
        }
        self.collect_replies(term);
        inject
    }

    /// Drops what the terminal no longer has (and the terminal's placements
    /// the store no longer has), refreshes which placements are on screen,
    /// then frees images that lost their last placement.
    fn reconcile(&mut self, term: &Terminal, out: &mut Vec<GraphicsCommand>, free: bool) {
        let placements = term.placements();
        let alt = self.alt;
        let store = &self.stores[alt as usize];
        if !self.stale && !free && placements.len() == store.metas.len() {
            return;
        }
        self.stale = false;
        let top = term.abs_line(0) as i64;
        let lines = term.lines() as i64;
        let store = &mut self.stores[alt as usize];
        let mut live = HashSet::with_capacity(placements.len());
        for p in placements {
            let known = store.metas.get(&p.placement_id).is_some_and(|m| {
                m.image == p.image_id && store.images.get(&m.image).is_some_and(|i| i.uid == m.uid)
            });
            if known {
                live.insert(p.placement_id);
                let row = p.line as i64 - top;
                if let Some(m) = store.metas.get_mut(&p.placement_id) {
                    m.on_screen = row < lines && row + p.rows.max(1) as i64 > 0;
                }
            } else {
                out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                    image_id: p.image_id,
                    placement_id: p.placement_id,
                }));
            }
        }
        store.metas.retain(|pid, _| live.contains(pid));
        if free {
            let unplaced: Vec<u32> = store
                .images
                .values()
                .filter(|i| !store.is_placed(i.id))
                .map(|i| i.id)
                .collect();
            for id in unplaced {
                self.remove_image(alt, id, out);
            }
        }
        self.free_orphans(out);
    }
}
