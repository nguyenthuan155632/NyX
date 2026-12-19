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
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use nyx_vt::{DeleteTarget, GraphicsCommand, GraphicsContext, GraphicsProtocol, Terminal};

use crate::base64;
use crate::decode::{self, Format, Pixels};
use crate::iterm;
use crate::kitty::Command;
use crate::medium;
use crate::placeholder;
use crate::{Draw, Frame, Layer, Waker};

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

    // ----- images -----------------------------------------------------------

    /// Removes an image with its placements. Placements in the terminal go
    /// by command when the image's screen is active, otherwise at the next
    /// `sync` on that screen.
    fn remove_image(&mut self, alt: bool, id: u32, out: &mut Vec<GraphicsCommand>) {
        let store = &mut self.stores[alt as usize];
        if let Some(image) = store.images.remove(&id) {
            self.used -= image.bytes;
            self.removed += 1;
            let before = store.metas.len();
            store.metas.retain(|_, p| p.image != id);
            store.virtuals.retain(|v| v.image != id);
            if store.metas.len() != before {
                if alt == self.alt {
                    out.push(GraphicsCommand::Delete(DeleteTarget::Image(id)));
                } else {
                    self.stale = true;
                }
            }
            self.cancel_decode(&image);
        }
    }

    /// Frees images without a client id that have no placements left.
    fn free_orphans(&mut self, out: &mut Vec<GraphicsCommand>) {
        let store = self.store();
        let orphans: Vec<u32> = store
            .images
            .values()
            .filter(|i| !i.client && !store.is_placed(i.id))
            .map(|i| i.id)
            .collect();
        for id in orphans {
            self.remove_image(self.alt, id, out);
        }
    }

    /// Makes room for `need` more bytes. Returns false if the budget is too
    /// small.
    fn evict(&mut self, need: usize, out: &mut Vec<GraphicsCommand>) -> bool {
        if need > self.budget {
            return false;
        }
        while self.used + need > self.budget {
            let mut best: Option<((bool, u64), bool, u32)> = None;
            for (si, store) in self.stores.iter().enumerate() {
                let active = si == self.alt as usize;
                // Images on screen go last. Images of virtual placements count
                // as visible: whether placeholder cells show them is not known
                // here.
                let visible: HashSet<u32> = if active {
                    store
                        .metas
                        .values()
                        .filter(|p| p.on_screen)
                        .map(|p| p.image)
                        .chain(store.virtuals.iter().map(|v| v.image))
                        .collect()
                } else {
                    HashSet::new()
                };
                for image in store.images.values() {
                    let key = (visible.contains(&image.id), image.used);
                    if best.as_ref().is_none_or(|b| key < b.0) {
                        best = Some((key, si == 1, image.id));
                    }
                }
            }
            match best {
                Some((_, alt, id)) => self.remove_image(alt, id, out),
                None => return false,
            }
        }
        true
    }

    fn insert_image(&mut self, image: Image, out: &mut Vec<GraphicsCommand>) {
        if self.store().images.len() >= MAX_IMAGES {
            let oldest = self
                .store()
                .images
                .values()
                .min_by_key(|i| i.used)
                .map(|i| i.id);
            if let Some(oldest) = oldest {
                self.remove_image(self.alt, oldest, out);
            }
        }
        self.used += image.bytes;
        self.store_mut().images.insert(image.id, image);
    }

    // ----- replies ----------------------------------------------------------

    fn reply(
        &mut self,
        keys: &str,
        quiet: u32,
        result: Result<(), String>,
        out: &mut Vec<GraphicsCommand>,
    ) {
        if let Some(text) = reply_text(keys, quiet, &result) {
            out.push(GraphicsCommand::Reply(text.into_bytes()));
        }
    }

    /// True while replies have to wait for a decode.
    pub(crate) fn replies_waiting(&self) -> bool {
        !self.queue.is_empty() || !self.fresh.is_empty()
    }

    /// Moves the terminal's replies (all produced before the command that
    /// just ended) into the queue, then that command's pending replies.
    fn collect_replies(&mut self, term: &mut Terminal) {
        if !self.replies_waiting() {
            return;
        }
        let r = term.take_replies();
        if !r.is_empty() {
            self.queue.push_back(Slot::Ready(r));
        }
        self.queue.extend(self.fresh.drain(..));
    }

    /// Replies that may be sent now, in order.
    pub(crate) fn take_replies(&mut self, term: &mut Terminal) -> Vec<u8> {
        if !self.replies_waiting() {
            return term.take_replies();
        }
        self.collect_replies(term);
        let mut out = Vec::new();
        while let Some(Slot::Ready(_)) = self.queue.front() {
            if let Some(Slot::Ready(bytes)) = self.queue.pop_front() {
                out.extend_from_slice(&bytes);
            }
        }
        out
    }

    /// Takes finished decodes. Returns true if anything changed.
    pub(crate) fn poll_into(&mut self, out: &mut Vec<GraphicsCommand>) -> bool {
        let Some(worker) = &self.worker else {
            return false;
        };
        let mut done = Vec::new();
        while let Ok(result) = worker.done.try_recv() {
            done.push(result);
        }
        let changed = !done.is_empty();
        for (job, result) in done {
            let found = (0..2).find_map(|s| {
                self.stores[s]
                    .images
                    .values()
                    .find(|i| i.job == job)
                    .map(|i| (s == 1, i.id))
            });
            let result = match (found, result) {
                (Some((alt, id)), Ok(pixels)) => {
                    let image = self.stores[alt as usize]
                        .images
                        .get_mut(&id)
                        .expect("found above");
                    // Done: removing the image below no longer cancels.
                    image.job = 0;
                    image.cancel = None;
                    if pixels.width == image.width && pixels.height == image.height {
                        image.pixels = Some(Arc::new(pixels));
                        Ok(())
                    } else {
                        self.remove_image(alt, id, out);
                        Err("EBADF:size changed while decoding".to_string())
                    }
                }
                (Some((alt, id)), Err(e)) => {
                    if let Some(image) = self.stores[alt as usize].images.get_mut(&id) {
                        image.job = 0;
                        image.cancel = None;
                    }
                    self.remove_image(alt, id, out);
                    Err(e)
                }
                // Removed while decoding: its reply went out then.
                (None, _) => continue,
            };
            self.resolve(job, &result);
        }
        changed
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

    // ----- kitty ------------------------------------------------------------

    fn apc_put(&mut self, mut data: &[u8]) {
        if self.apc.mode == ApcMode::Control {
            match data.iter().position(|&b| b == b';') {
                Some(semi) => {
                    self.push_control(&data[..semi]);
                    self.begin_payload();
                    data = &data[semi + 1..];
                }
                None => {
                    self.push_control(data);
                    return;
                }
            }
        }
        if self.apc.mode == ApcMode::Payload && !data.is_empty() {
            if self.apc.to_loading {
                if let Some(loading) = &mut self.loading
                    && loading.error.is_none()
                {
                    let limit = self.budget;
                    if loading.b64.feed(data, &mut loading.data, limit).is_err() {
                        loading.error = Some("EFBIG:transmission too large".into());
                        loading.data = Vec::new();
                    }
                }
            } else if self
                .apc
                .b64
                .feed(data, &mut self.apc.payload, MAX_CONTROL)
                .is_err()
            {
                self.apc.overflow = true;
            }
        }
    }

    fn push_control(&mut self, data: &[u8]) {
        if self.apc.control.len() + data.len() > MAX_CONTROL {
            self.apc.overflow = true;
        } else {
            self.apc.control.extend_from_slice(data);
        }
    }

    fn begin_payload(&mut self) {
        self.apc.mode = ApcMode::Payload;
        let cmd = if self.apc.overflow {
            Err("EINVAL:control data too long".to_string())
        } else {
            Command::parse(&self.apc.control)
        };
        if let Ok(cmd) = &cmd {
            let continuation = self
                .loading
                .as_ref()
                .is_some_and(|l| is_continuation(cmd, &l.cmd));
            let direct = cmd.medium == b'd' && matches!(cmd.action, b't' | b'T' | b'q');
            self.apc.continuation = continuation;
            if continuation {
                self.apc.to_loading = true;
            } else if direct {
                // A query between the chunks of a transmission is answered on
                // its own and does not cancel the transmission.
                if cmd.action == b'q'
                    && self.held.is_none()
                    && self.loading.as_ref().is_some_and(|l| l.cmd.action != b'q')
                {
                    self.held = self.loading.take();
                }
                self.loading = Some(Loading {
                    cmd: cmd.clone(),
                    data: Vec::new(),
                    b64: base64::Decoder::default(),
                    error: None,
                });
                self.apc.to_loading = true;
            }
        }
        self.apc.cmd = Some(cmd);
    }

    fn apc_end(&mut self, terminated: bool, out: &mut Vec<GraphicsCommand>) {
        let mode = std::mem::take(&mut self.apc.mode);
        if mode == ApcMode::Ignore {
            return;
        }
        if mode == ApcMode::Control {
            self.begin_payload();
        }
        let Some(cmd) = self.apc.cmd.take() else {
            return;
        };
        if !terminated {
            if self.apc.to_loading {
                self.loading = self.held.take();
            }
            return;
        }
        self.poll_into(out);
        // Without readable keys there is no id to reply to.
        if let Ok(cmd) = cmd {
            self.execute(cmd, out);
        }
    }

    fn execute(&mut self, cmd: Command, out: &mut Vec<GraphicsCommand>) {
        match cmd.action {
            b't' | b'T' | b'q' => {
                if self.apc.to_loading {
                    let Some(loading) = self.loading.as_mut() else {
                        return;
                    };
                    loading.cmd.more = cmd.more;
                    if self.apc.continuation && cmd.has(b'q') {
                        loading.cmd.quiet = cmd.quiet;
                    }
                    if loading.cmd.more {
                        return;
                    }
                    let Some(loading) = self.loading.take() else {
                        return;
                    };
                    self.loading = self.held.take();
                    let data = match loading.error {
                        Some(e) => Err(e),
                        None => Ok(loading.data),
                    };
                    self.transmit(loading.cmd, data, out);
                } else {
                    let data = if self.apc.overflow {
                        Err("EINVAL:file name too long".to_string())
                    } else {
                        medium::read(&cmd, &self.apc.payload, self.budget)
                    };
                    self.transmit(cmd, data, out);
                }
            }
            b'p' => {
                let found = if cmd.id != 0 {
                    Some(cmd.id).filter(|id| self.store().images.contains_key(id))
                } else if cmd.number != 0 {
                    self.store().by_number(cmd.number)
                } else {
                    None
                };
                let keys = cmd.reply_keys(found.unwrap_or(cmd.id));
                match found {
                    Some(id) => {
                        let result = self.place(id, &cmd, out);
                        self.reply(&keys, cmd.quiet, result, out);
                    }
                    None => self.reply(&keys, cmd.quiet, Err("ENOENT:no such image".into()), out),
                }
            }
            b'd' => self.delete(&cmd, out),
            _ => {
                // Animation (a=f, a=a, a=c) and anything else.
                let keys = cmd.reply_keys(cmd.id);
                self.reply(
                    &keys,
                    cmd.quiet,
                    Err("EINVAL:unsupported action".into()),
                    out,
                );
            }
        }
    }

    fn transmit(
        &mut self,
        cmd: Command,
        data: Result<Vec<u8>, String>,
        out: &mut Vec<GraphicsCommand>,
    ) {
        let query = cmd.action == b'q';
        let id = if cmd.id != 0 || query || cmd.number == 0 {
            cmd.id
        } else {
            self.store_mut().internal_id()
        };
        let keys = cmd.reply_keys(id);
        let prepared = data.and_then(|data| self.prepare(&cmd, data, query));
        let (width, height, ready) = match prepared {
            Ok(p) => p,
            Err(e) => {
                self.reply(&keys, cmd.quiet, Err(e), out);
                return;
            }
        };
        if query {
            self.reply(&keys, cmd.quiet, Ok(()), out);
            return;
        }
        let bytes = width as usize * height as usize * 4;
        let (client, id) = if id == 0 {
            (false, self.store_mut().internal_id())
        } else {
            (true, id)
        };
        // A new transmission under the same id replaces the image and its
        // placements.
        self.remove_image(self.alt, id, out);
        if !self.evict(bytes, out) {
            self.reply(
                &keys,
                cmd.quiet,
                Err("ENOSPC:image larger than the memory budget".into()),
                out,
            );
            return;
        }
        self.tick += 1;
        let (pixels, job, cancel) = match ready {
            Ready::Now(pixels) => (Some(Arc::new(pixels)), 0, None),
            Ready::Later(format, data) => match self.submit(format, data) {
                Ok((job, cancel)) => (None, job, Some(cancel)),
                Err(e) => {
                    self.reply(&keys, cmd.quiet, Err(e), out);
                    return;
                }
            },
        };
        let image = Image {
            id,
            client,
            number: cmd.number,
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            pixels,
            job,
            cancel,
            bytes,
            used: self.tick,
        };
        self.insert_image(image, out);

        let mut result = Ok(());
        if cmd.action == b'T' {
            result = self.place(id, &cmd, out);
        }
        if job != 0 && result.is_ok() && client {
            // A reply that may still turn into an error waits in line; one
            // that can never be sent does not hold anything up.
            if cmd.quiet < 2 {
                self.fresh.push(Slot::Pending {
                    job,
                    keys,
                    quiet: cmd.quiet,
                });
            }
        } else if client {
            self.reply(&keys, cmd.quiet, result, out);
        }
        if !client && cmd.action != b'T' {
            self.free_orphans(out);
        }
    }

    /// Validates and decodes (or schedules decoding of) transmitted data.
    fn prepare(
        &mut self,
        cmd: &Command,
        data: Vec<u8>,
        query: bool,
    ) -> Result<(u32, u32, Ready), String> {
        let raw_bpp = match cmd.format {
            24 => Some(3),
            32 => Some(4),
            100 => None,
            f => return Err(format!("EINVAL:unknown format {f}")),
        };
        // Raw pixels are refused by their declared size before anything is
        // inflated or copied, as PNGs are by their header.
        if raw_bpp.is_some() && decode::checked_size(cmd.width, cmd.height)? > self.budget {
            return Err("ENOSPC:image larger than the memory budget".into());
        }
        let data = match cmd.compression {
            0 => data,
            b'z' => {
                let limit = match raw_bpp {
                    Some(bpp) => decode::checked_size(cmd.width, cmd.height)? / 4 * bpp,
                    None => self.budget,
                };
                decode::inflate(&data, limit.min(self.budget))?
            }
            c => return Err(format!("EINVAL:unknown compression {}", c as char)),
        };
        if data.is_empty() {
            return Err("ENODATA:no image data".into());
        }
        match raw_bpp {
            Some(bpp) => {
                let pixels = decode::raw(&data, cmd.width, cmd.height, bpp)?;
                Ok((pixels.width, pixels.height, Ready::Now(pixels)))
            }
            None => {
                if decode::sniff(&data) != Some(Format::Png) {
                    return Err("EBADF:not a PNG".into());
                }
                self.prepare_encoded(Format::Png, data, query)
            }
        }
    }

    fn prepare_encoded(
        &mut self,
        format: Format,
        data: Vec<u8>,
        sync: bool,
    ) -> Result<(u32, u32, Ready), String> {
        let (w, h) = decode::dimensions(format, &data)?;
        // Refused before decoding, so that a small file declaring a huge
        // image never allocates its pixels.
        if w as usize * h as usize * 4 > self.budget {
            return Err("ENOSPC:image larger than the memory budget".into());
        }
        if !sync && self.waker.is_some() && w as u64 * h as u64 > ASYNC_PIXELS {
            return Ok((w, h, Ready::Later(format, data)));
        }
        let pixels = decode::decode(format, &data)?;
        Ok((pixels.width, pixels.height, Ready::Now(pixels)))
    }

    fn submit(&mut self, format: Format, data: Vec<u8>) -> Result<(u64, Arc<AtomicBool>), String> {
        if self.worker.is_none() {
            let waker = self.waker.clone().ok_or("EINVAL:no decoder")?;
            self.worker = Some(Worker::spawn(waker).ok_or("EINVAL:cannot start decoder")?);
        }
        self.next_job += 1;
        let id = self.next_job;
        let worker = self.worker.as_ref().ok_or("EINVAL:no decoder")?;
        let cancel = Arc::new(AtomicBool::new(false));
        worker
            .jobs
            .send(Job {
                id,
                format,
                data,
                cancel: cancel.clone(),
            })
            .map_err(|_| "EINVAL:decoder stopped")?;
        Ok((id, cancel))
    }

    /// Puts image `id` at the cursor (or makes a virtual placement).
    fn place(
        &mut self,
        id: u32,
        cmd: &Command,
        out: &mut Vec<GraphicsCommand>,
    ) -> Result<(), String> {
        if cmd.has(b'P') || cmd.has(b'Q') {
            return Err("EINVAL:relative placements are not supported".into());
        }
        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let image = self.store().images.get(&id).ok_or("ENOENT:no such image")?;
        let (iw, ih) = (image.width, image.height);
        let x = cmd.src_x.min(iw);
        let y = cmd.src_y.min(ih);
        let sw = if cmd.src_w == 0 {
            iw - x
        } else {
            cmd.src_w.min(iw - x)
        };
        let sh = if cmd.src_h == 0 {
            ih - y
        } else {
            cmd.src_h.min(ih - y)
        };
        if sw == 0 || sh == 0 {
            return Err("EINVAL:empty source rectangle".into());
        }
        let (cols, rows) = (cmd.cols.min(MAX_CELLS), cmd.rows.min(MAX_CELLS));
        let src = [x as f32, y as f32, sw as f32, sh as f32];
        if cmd.unicode != 0 {
            // Shown only through placeholder cells: not at the cursor, and
            // the cursor stays where it is.
            self.add_virtual(Virtual {
                image: id,
                id: cmd.placement,
                cols,
                rows,
                src,
                z: cmd.z,
            });
            return Ok(());
        }
        let x_off = (cmd.x_off as f32).min(cw - 1.0);
        let y_off = (cmd.y_off as f32).min(ch - 1.0);
        // As in kitty, an image given `c` or `r` ends at the edge of those
        // cells: the offset into the first cell comes out of its size. With
        // neither it keeps its own size and the offset adds to the cells.
        let (dw, dh) = match (cols, rows) {
            (0, 0) => (sw as f32, sh as f32),
            (c, 0) => {
                let w = c as f32 * cw - x_off;
                (w, w * sh as f32 / sw as f32)
            }
            (0, r) => {
                let h = r as f32 * ch - y_off;
                (h * sw as f32 / sh as f32, h)
            }
            (c, r) => (c as f32 * cw - x_off, r as f32 * ch - y_off),
        };
        self.add_placement(
            id,
            cmd.placement,
            src,
            (dw, dh),
            (x_off, y_off),
            (cols, rows),
            cmd.z,
            cmd.cursor_movement != 1,
            out,
        );
        Ok(())
    }

    fn add_virtual(&mut self, v: Virtual) {
        self.tick += 1;
        let tick = self.tick;
        let store = self.store_mut();
        // A new placement with the same id replaces the old one, as for
        // ordinary placements; id 0 too, so that repeating the command does
        // not pile up placements.
        store
            .virtuals
            .retain(|old| !(old.image == v.image && old.id == v.id));
        if store.virtuals.len() >= MAX_PLACEMENTS {
            store.virtuals.remove(0);
        }
        if let Some(image) = store.images.get_mut(&v.image) {
            image.used = tick;
        }
        store.virtuals.push(v);
    }

    fn next_pid(&mut self) -> u32 {
        loop {
            self.next_pid = self.next_pid.wrapping_add(1).max(1);
            let pid = self.next_pid;
            if !self.stores.iter().any(|s| s.metas.contains_key(&pid)) {
                return pid;
            }
        }
    }

    /// Adds a placement of `dw` x `dh` pixels at the cursor.
    #[allow(clippy::too_many_arguments)]
    fn add_placement(
        &mut self,
        image: u32,
        client_pid: u32,
        src: [f32; 4],
        (dw, dh): (f32, f32),
        (x_off, y_off): (f32, f32),
        (cols, rows): (u32, u32),
        z: i32,
        move_cursor: bool,
        out: &mut Vec<GraphicsCommand>,
    ) {
        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let cells = |n: u32, len: f32, cell: f32| {
            if n != 0 {
                n
            } else {
                ((len / cell).ceil() as u32).clamp(1, MAX_CELLS)
            }
        };
        let cols = cells(cols, x_off + dw, cw);
        let rows = cells(rows, y_off + dh, ch);
        self.tick += 1;
        let tick = self.tick;
        let pid = self.next_pid();
        let alt = self.alt;
        let store = &mut self.stores[alt as usize];
        // The same client placement id replaces the earlier placement.
        if client_pid != 0 {
            let old: Vec<u32> = store
                .metas
                .iter()
                .filter(|(_, m)| m.image == image && m.client_pid == client_pid)
                .map(|(pid, _)| *pid)
                .collect();
            for old in old {
                store.metas.remove(&old);
                out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                    image_id: image,
                    placement_id: old,
                }));
            }
        }
        if store.metas.len() >= MAX_PLACEMENTS {
            let oldest = store
                .metas
                .iter()
                .min_by_key(|(_, m)| m.tick)
                .map(|(pid, m)| (*pid, m.image));
            if let Some((old, old_image)) = oldest {
                store.metas.remove(&old);
                out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                    image_id: old_image,
                    placement_id: old,
                }));
            }
        }
        let uid = store.images.get(&image).map_or(0, |i| i.uid);
        store.metas.insert(
            pid,
            Meta {
                image,
                uid,
                client_pid,
                src,
                x_off: x_off / cw,
                y_off: y_off / ch,
                w: (dw / cw).min(MAX_CELLS as f32),
                h: (dh / ch).min(MAX_CELLS as f32),
                z,
                tick,
                on_screen: true,
            },
        );
        if let Some(image) = store.images.get_mut(&image) {
            image.used = tick;
        }
        out.push(GraphicsCommand::Place {
            image_id: image,
            placement_id: pid,
            cols: cols as u16,
            rows: rows as u16,
            offset_px: (x_off as u16, y_off as u16),
            z,
            move_cursor,
        });
        if move_cursor && self.ctx.col + cols as usize >= self.ctx.cols {
            self.deferred.push(Deferred::WrapCursor {
                start: self.ctx.line,
                rows: rows.max(1) as usize,
            });
        }
    }

    fn delete(&mut self, cmd: &Command, out: &mut Vec<GraphicsCommand>) {
        let what = cmd.delete;
        let free = what.is_ascii_uppercase();
        let alt = self.alt;
        let lines = self.ctx.lines;
        let (cx, cy) = (cmd.src_x as i64 - 1, cmd.src_y as i64 - 1);
        let cell = |v: i64| u16::try_from(v).ok();
        // Images whose placements were all selected; `None` when the
        // selection is by position and only the terminal knows.
        let mut targets: Option<Vec<u32>> = None;
        let mut by_position = Vec::new();
        match what.to_ascii_lowercase() {
            // Only deletes by image id, number or id range reach virtual
            // placements: the others select by screen position, which
            // virtual placements do not have.
            b'a' => {
                // Placements visible on screen: every placement crossing a
                // screen line.
                for l in 0..lines.min(u16::MAX as usize) {
                    by_position.push(DeleteTarget::Row(l as u16));
                }
            }
            b'c' => {
                if let (Some(c), Some(l)) = (cell(self.ctx.col as i64), cell(self.ctx.line as i64))
                {
                    by_position.push(DeleteTarget::AtCell(c, l));
                }
            }
            b'p' => {
                if let (Some(c), Some(l)) = (cell(cx), cell(cy)) {
                    by_position.push(DeleteTarget::AtCell(c, l));
                }
            }
            b'q' => self.deferred.push(Deferred::AtCellZ {
                col: cx,
                line: cy,
                z: cmd.z,
            }),
            b'x' => {
                if let Some(c) = cell(cx) {
                    by_position.push(DeleteTarget::Column(c));
                }
            }
            b'y' => {
                if let Some(l) = cell(cy) {
                    by_position.push(DeleteTarget::Row(l));
                }
            }
            b'z' => by_position.push(DeleteTarget::ZIndex(cmd.z)),
            b'i' => {
                self.delete_image_placements(cmd.id, cmd.placement, out);
                targets = Some(vec![cmd.id]);
            }
            b'n' => {
                let found = self.store().by_number(cmd.number);
                if let Some(image) = found {
                    self.delete_image_placements(image, cmd.placement, out);
                }
                targets = Some(found.into_iter().collect());
            }
            b'r' => {
                let range = cmd.src_x..=cmd.src_y;
                let ids: Vec<u32> = self
                    .store()
                    .images
                    .keys()
                    .copied()
                    .filter(|id| range.contains(id))
                    .collect();
                for &id in &ids {
                    self.delete_image_placements(id, 0, out);
                }
                targets = Some(ids);
            }
            _ => return,
        }
        out.extend(by_position.into_iter().map(GraphicsCommand::Delete));
        let positional = targets.is_none();
        if positional {
            // The terminal knows which placements went; the store learns it
            // at the next sync.
            self.stale = true;
        }
        if free {
            match targets {
                Some(ids) => {
                    let store = &self.stores[alt as usize];
                    let unplaced: Vec<u32> = ids
                        .into_iter()
                        .filter(|id| store.images.contains_key(id) && !store.is_placed(*id))
                        .collect();
                    for id in unplaced {
                        self.remove_image(alt, id, out);
                    }
                }
                None => self.deferred.push(Deferred::FreeUnplaced),
            }
        }
        if !positional {
            self.free_orphans(out);
        }
    }

    /// Deletes the placements (ordinary and virtual) of image `id`, or only
    /// those with client placement id `pid` when it is not 0.
    fn delete_image_placements(&mut self, id: u32, pid: u32, out: &mut Vec<GraphicsCommand>) {
        let store = self.store_mut();
        store
            .virtuals
            .retain(|v| !(v.image == id && (pid == 0 || v.id == pid)));
        if pid == 0 {
            let before = store.metas.len();
            store.metas.retain(|_, m| m.image != id);
            if store.metas.len() != before {
                out.push(GraphicsCommand::Delete(DeleteTarget::Image(id)));
            }
        } else {
            let gone: Vec<u32> = store
                .metas
                .iter()
                .filter(|(_, m)| m.image == id && m.client_pid == pid)
                .map(|(p, _)| *p)
                .collect();
            for p in gone {
                store.metas.remove(&p);
                out.push(GraphicsCommand::Delete(DeleteTarget::Placement {
                    image_id: id,
                    placement_id: p,
                }));
            }
        }
    }

    // ----- iTerm2 -----------------------------------------------------------

    fn iterm_put(&mut self, chunk: &[u8]) {
        match &mut self.iterm {
            Iterm::Ignore => {}
            Iterm::Args(buf) => {
                let colon = chunk.iter().position(|&b| b == b':');
                let head = &chunk[..colon.unwrap_or(chunk.len())];
                if buf.len() + head.len() > MAX_CONTROL {
                    self.iterm = Iterm::Ignore;
                    return;
                }
                buf.extend_from_slice(head);
                let Some(colon) = colon else {
                    return;
                };
                // Only `File=` carries a whole image; multipart transfers
                // are not supported.
                let Some(args) = buf.strip_prefix(b"File=") else {
                    self.iterm = Iterm::Ignore;
                    return;
                };
                let args = iterm::Args::parse(args);
                if !args.inline {
                    // A download: dropped without decoding or storing it.
                    self.iterm = Iterm::Ignore;
                    return;
                }
                let limit = self.budget.min(MAX_ITERM_FILE);
                self.iterm = Iterm::Data {
                    args,
                    data: Vec::new(),
                    b64: base64::Decoder::default(),
                    limit,
                };
                self.iterm_put(&chunk[colon + 1..]);
            }
            Iterm::Data {
                data, b64, limit, ..
            } => {
                if b64.feed(chunk, data, *limit).is_err() {
                    self.iterm = Iterm::Ignore;
                }
            }
        }
    }

    fn iterm_end(&mut self, state: Iterm, out: &mut Vec<GraphicsCommand>) {
        let Iterm::Data { args, data, .. } = state else {
            return;
        };
        if args.size.is_some_and(|s| s != data.len()) && args.size != Some(0) {
            // A size mismatch means the transfer was damaged.
            return;
        }
        let Some(format) = decode::sniff(&data) else {
            return;
        };
        let Ok((iw, ih, ready)) = self.prepare_encoded(format, data, false) else {
            return;
        };
        let bytes = iw as usize * ih as usize * 4;
        if !self.evict(bytes, out) {
            return;
        }
        let (pixels, job, cancel) = match ready {
            Ready::Now(pixels) => (Some(Arc::new(pixels)), 0, None),
            Ready::Later(format, data) => match self.submit(format, data) {
                Ok((job, cancel)) => (None, job, Some(cancel)),
                Err(_) => return,
            },
        };
        self.tick += 1;
        let id = self.store_mut().internal_id();
        let image = Image {
            id,
            client: false,
            number: 0,
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            width: iw,
            height: ih,
            pixels,
            job,
            cancel,
            bytes,
            used: self.tick,
        };
        self.insert_image(image, out);

        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let (screen_w, screen_h) = (self.ctx.cols as f32 * cw, self.ctx.lines as f32 * ch);
        let (iwf, ihf) = (iw as f32, ih as f32);
        let w = args.width.px(cw, screen_w);
        let h = args.height.px(ch, screen_h);
        let (dw, dh) = match (w, h) {
            (None, None) => {
                let scale = (screen_w / iwf).min(1.0);
                (iwf * scale, ihf * scale)
            }
            (Some(w), None) => (w, w * ihf / iwf),
            (None, Some(h)) => (h * iwf / ihf, h),
            (Some(w), Some(h)) if args.preserve_aspect => {
                let scale = (w / iwf).min(h / ihf);
                (iwf * scale, ihf * scale)
            }
            (Some(w), Some(h)) => (w, h),
        };
        // Width is limited to the screen above; a height left to the image
        // is limited to iTerm2's 255 rows, the width shrinking with it.
        let max_h = ITERM_MAX_ROWS as f32 * ch;
        let (dw, dh) = if h.is_none() && dh > max_h {
            (dw * max_h / dh, max_h)
        } else {
            (dw, dh)
        };
        let (dw, dh) = (
            dw.clamp(1.0, MAX_CELLS as f32 * cw),
            dh.clamp(1.0, MAX_CELLS as f32 * ch),
        );
        let src = [0.0, 0.0, iwf, ihf];
        self.add_placement(id, 0, src, (dw, dh), (0.0, 0.0), (0, 0), 0, true, out);
    }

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
        let mut cells = Vec::new();
        for y in 0..term.lines() {
            let row = term.viewport_row(y);
            if !row.cells().iter().any(|c| c.ch == placeholder::PLACEHOLDER) {
                continue;
            }
            cells.clear();
            for (col, c) in row.cells().iter().enumerate() {
                if c.ch != placeholder::PLACEHOLDER {
                    continue;
                }
                frame.placeholders.push((y, col));
                if store.virtuals.is_empty() {
                    continue;
                }
                cells.push(placeholder::Cell {
                    col,
                    fg: placeholder::color_id(c.fg),
                    underline: row
                        .extra(c)
                        .and_then(|e| e.underline_color)
                        .map_or(0, placeholder::color_id),
                    marks: row.zerowidth(col),
                });
            }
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
            placeholder_draw(store, cell, row, &r, out);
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
        placeholder_draw(store, cell, row, &r, out);
    }
}

fn placeholder_draw(store: &Store, cell: (f32, f32), row: usize, r: &Run, out: &mut Vec<Draw>) {
    // Placement 0 means any virtual placement of the image; the latest wins.
    let Some(v) = store
        .virtuals
        .iter()
        .rev()
        .find(|v| v.image == r.image && (r.placement == 0 || v.id == r.placement))
    else {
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
struct Run {
    image: u32,
    placement: u32,
    /// Image row and first image column, in cells of the placement box.
    row: u32,
    col: u32,
    screen_col: usize,
    len: u32,
}

enum Ready {
    Now(Pixels),
    Later(Format, Vec<u8>),
}

/// Whether `cmd` continues the chunked transmission started by `first`.
/// After the first chunk only `m` and `q` count, as in kitty: any other keys
/// a direct transmission repeats (or changes) are ignored. A query between
/// the chunks of a transmission is a command of its own.
fn is_continuation(cmd: &Command, first: &Command) -> bool {
    cmd.medium == b'd'
        && match cmd.action {
            b't' | b'T' => true,
            b'q' => first.action == b'q',
            _ => false,
        }
}

fn reply_text(keys: &str, quiet: u32, result: &Result<(), String>) -> Option<String> {
    if keys.is_empty() {
        return None;
    }
    let msg = match result {
        Ok(()) if quiet == 0 => "OK",
        Err(e) if quiet < 2 => e.as_str(),
        _ => return None,
    };
    Some(format!("\x1b_G{keys};{msg}\x1b\\"))
}
