//! Inline images: the kitty graphics protocol and iTerm2's `OSC 1337 ; File`.
//!
//! Images live in one store per screen (main and alternate). A placement is
//! anchored to an absolute line: its grid line plus the number of lines the
//! screen had scrolled into history when it was made. Scrolling the whole
//! screen only bumps that counter, so placements move with the text and into
//! scrollback without touching them; partial scroll regions, resizes and
//! clears adjust them explicitly.
//!
//! Decoded pixels count against a per-terminal budget. When it is exceeded the
//! least recently used images that are not on screen go first.
//!
//! Large PNG/JPEG/GIF data is decoded on a worker thread when a waker is set.
//! Replies written back to the PTY keep their order: while a decode is
//! pending, later replies (also the terminal's own, such as device
//! attributes) wait behind it.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use crate::event::Event;

pub mod base64;
pub mod decode;
pub mod kitty;
pub mod placeholder;

pub use decode::Pixels;
use decode::Format;
use kitty::Command;

/// Default budget for decoded image data per terminal, as in kitty.
pub const DEFAULT_BUDGET: usize = 320 << 20;

/// Control data longer than this is malformed.
const MAX_CONTROL: usize = 4096;
/// Images and placements kept per screen.
const MAX_IMAGES: usize = 4096;
const MAX_PLACEMENTS: usize = 4096;
/// Largest placement in cells, in either direction.
const MAX_CELLS: u32 = 1000;
/// Images with more pixels than this decode on the worker thread.
const ASYNC_PIXELS: u64 = 1 << 20;
/// z-index below which images go under cell backgrounds too.
pub const BELOW_BACKGROUND: i32 = i32::MIN / 2;

static NEXT_UID: AtomicU64 = AtomicU64::new(1);

/// Called from the decoding thread when results are ready; the owner then
/// calls `Term::poll_images` on its own thread.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// One placement to draw, in cell units relative to the viewport's top-left.
#[derive(Debug, Clone)]
pub struct ImageDraw {
    /// Unique for the lifetime of the process; new for every transmission.
    pub uid: u64,
    pub pixels: Arc<Pixels>,
    /// Source rectangle in image pixels: x, y, width, height.
    pub src: [f32; 4],
    /// Destination: left, top, width, height in cells (fractions allowed).
    pub dst: [f32; 4],
    pub z: i32,
}

/// Cursor and screen geometry the commands need.
#[derive(Debug, Clone, Copy)]
pub struct Ctx {
    pub line: i32,
    pub col: usize,
    pub lines: usize,
    pub cols: usize,
}

struct Image {
    /// Client id (`i=`), or an internal one when `client` is false.
    id: u32,
    client: bool,
    number: u32,
    uid: u64,
    width: u32,
    height: u32,
    pixels: Option<Arc<Pixels>>,
    /// Decode job in flight; 0 when none.
    job: u64,
    bytes: usize,
    used: u64,
}

#[derive(Debug, Clone)]
struct Placement {
    image: u32,
    id: u32,
    /// Grid line plus the store's `scrolled` when placed.
    line: i64,
    col: u32,
    /// Offset in the first cell and size, in cells.
    x_off: f32,
    y_off: f32,
    w: f32,
    h: f32,
    src: [f32; 4],
    /// Cells covered.
    cols: u32,
    rows: u32,
    z: i32,
}

/// A placement made with `U=1`: never drawn by itself, it says how
/// Unicode placeholder cells show the image. It has no position on screen,
/// so scrolling and clearing leave it alone.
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

#[derive(Default)]
struct Store {
    images: HashMap<u32, Image>,
    placements: Vec<Placement>,
    virtuals: Vec<Virtual>,
    /// Lines scrolled into history (or off the top) so far.
    scrolled: i64,
    next_internal: u32,
}

impl Store {
    fn top(&self, p: &Placement) -> i64 {
        p.line - self.scrolled
    }

    fn on_screen(&self, p: &Placement, lines: usize) -> bool {
        let top = self.top(p);
        top < lines as i64 && top + p.rows as i64 > 0
    }

    fn internal_id(&mut self) -> u32 {
        loop {
            self.next_internal = self.next_internal.wrapping_add(1) | (1 << 31);
            if !self.images.contains_key(&self.next_internal) {
                return self.next_internal;
            }
        }
    }

    fn by_number(&self, number: u32) -> Option<u32> {
        self.images.values().filter(|i| i.number == number).max_by_key(|i| i.uid).map(|i| i.id)
    }

    /// Whether image `id` has a placement of either kind.
    fn is_placed(&self, id: u32) -> bool {
        self.placements.iter().any(|p| p.image == id) || self.virtuals.iter().any(|v| v.image == id)
    }
}

enum Slot {
    Ready(Option<Event>),
    Pending { job: u64, keys: String, quiet: u32 },
}

struct Job {
    id: u64,
    format: Format,
    data: Vec<u8>,
}

struct Worker {
    jobs: Sender<Job>,
    done: Receiver<(u64, Result<Pixels, String>)>,
}

impl Worker {
    fn spawn(waker: Waker) -> Option<Self> {
        let (jobs, job_rx) = mpsc::channel::<Job>();
        let (done_tx, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("image decoder".into())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let result = decode::decode(job.format, &job.data);
                    drop(job.data);
                    if done_tx.send((job.id, result)).is_err() {
                        break;
                    }
                    waker();
                }
            })
            .ok()?;
        Some(Self { jobs, done })
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum ApcMode {
    #[default]
    Ignore,
    First,
    Control,
    Payload,
}

/// Parse state of the APC string being received.
#[derive(Default)]
struct Apc {
    mode: ApcMode,
    control: Vec<u8>,
    cmd: Option<Result<Command, String>>,
    /// The payload goes to `Graphics::loading`.
    to_loading: bool,
    /// This command continues the transmission in `Graphics::loading`.
    continuation: bool,
    /// Small decoded payload (file names) when not loading.
    payload: Vec<u8>,
    b64: base64::Decoder,
    overflow: bool,
}

/// A direct transmission spread over several chunks.
struct Loading {
    cmd: Command,
    data: Vec<u8>,
    b64: base64::Decoder,
    error: Option<String>,
}

pub struct Graphics {
    stores: [Store; 2],
    alt: bool,
    budget: usize,
    used: usize,
    tick: u64,
    cell: (u32, u32),
    /// Screen lines, as of the last command.
    lines: usize,
    apc: Apc,
    loading: Option<Loading>,
    replies: VecDeque<Slot>,
    waker: Option<Waker>,
    worker: Option<Worker>,
    next_job: u64,
    /// Bumped whenever an image goes away, so renderers can drop textures.
    removed: u64,
    /// A command ran since the last `take_changed`.
    changed: bool,
}

impl Default for Graphics {
    fn default() -> Self {
        Self::new(DEFAULT_BUDGET)
    }
}

impl Graphics {
    pub fn new(budget: usize) -> Self {
        Self {
            stores: Default::default(),
            alt: false,
            budget,
            used: 0,
            tick: 0,
            cell: (10, 20),
            lines: 24,
            apc: Apc::default(),
            loading: None,
            replies: VecDeque::new(),
            waker: None,
            worker: None,
            next_job: 0,
            removed: 0,
            changed: false,
        }
    }

    pub fn set_budget(&mut self, budget: usize) {
        self.budget = budget;
        self.evict(0);
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Bytes of decoded image data held (including reserved for decodes in flight).
    pub fn used(&self) -> usize {
        self.used
    }

    pub fn image_count(&self) -> usize {
        self.stores.iter().map(|s| s.images.len()).sum()
    }

    pub fn placement_count(&self) -> usize {
        self.stores[self.alt as usize].placements.len()
    }

    /// Virtual placements (`U=1`) of the active screen.
    pub fn virtual_count(&self) -> usize {
        self.stores[self.alt as usize].virtuals.len()
    }

    /// Whether Unicode placeholder cells can show anything on the active
    /// screen. When not, the grid need not be searched for them.
    #[inline]
    pub fn has_virtual(&self) -> bool {
        !self.stores[self.alt as usize].virtuals.is_empty()
    }

    pub fn set_cell_size(&mut self, width: u32, height: u32) {
        self.cell = (width.max(1), height.max(1));
    }

    pub fn set_waker(&mut self, waker: Option<Waker>) {
        self.waker = waker;
        self.worker = None;
    }

    fn fingerprint(&self) -> (u64, u64, usize, usize, usize) {
        let store = &self.stores[self.alt as usize];
        (self.tick, self.removed, store.images.len(), store.placements.len(), store.virtuals.len())
    }

    /// Whether image state may have changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Changes whenever an image is removed.
    pub fn removed_generation(&self) -> u64 {
        self.removed
    }

    /// Whether an image with this uid still exists.
    pub fn has_uid(&self, uid: u64) -> bool {
        self.stores.iter().any(|s| s.images.values().any(|i| i.uid == uid))
    }

    fn store(&mut self) -> &mut Store {
        &mut self.stores[self.alt as usize]
    }

    /// True when the active screen has no placements, the common case.
    #[inline]
    pub fn idle(&self) -> bool {
        self.stores[self.alt as usize].placements.is_empty()
    }

    /// Placements of the active screen that are in view, ordered by z.
    pub fn draws(&self, lines: usize, display_offset: usize, out: &mut Vec<ImageDraw>) {
        let store = &self.stores[self.alt as usize];
        let start = out.len();
        for p in &store.placements {
            let Some(image) = store.images.get(&p.image) else { continue };
            let Some(pixels) = &image.pixels else { continue };
            let row = store.top(p) + display_offset as i64;
            if row >= lines as i64 || row + p.rows as i64 <= 0 {
                continue;
            }
            out.push(ImageDraw {
                uid: image.uid,
                pixels: pixels.clone(),
                src: p.src,
                dst: [p.col as f32 + p.x_off, row as f32 + p.y_off, p.w, p.h],
                z: p.z,
            });
        }
        out[start..].sort_by_key(|d| d.z);
    }

    /// Draws for the Unicode placeholder cells of screen row `row`, given in
    /// column order. Consecutive cells showing consecutive columns of the
    /// same image row become one draw.
    pub fn placeholder_row<'a>(
        &self,
        row: usize,
        cells: impl IntoIterator<Item = placeholder::Cell<'a>>,
        out: &mut Vec<ImageDraw>,
    ) {
        let store = &self.stores[self.alt as usize];
        if store.virtuals.is_empty() {
            return;
        }
        // The placeholder directly to the left: column, colours, position.
        let mut left: Option<(usize, u32, u32, placeholder::Position)> = None;
        let mut run: Option<Run> = None;
        for cell in cells {
            let adjacent = left.filter(|l| l.0.checked_add(1) == Some(cell.col)).map(|l| (l.1, l.2, l.3));
            let pos = placeholder::infer(&cell, adjacent);
            left = Some((cell.col, cell.fg, cell.underline, pos));
            let image = placeholder::image_id(cell.fg, pos.msb);
            if let Some(r) = &mut run
                && Some(r.image) == image
                && r.placement == cell.underline
                && r.row == pos.row
                && r.screen_col + r.len as usize == cell.col
                && r.col.checked_add(r.len) == Some(pos.col)
            {
                r.len += 1;
                continue;
            }
            if let Some(r) = run.take() {
                self.placeholder_draw(store, row, &r, out);
            }
            run = image.map(|image| Run {
                image,
                placement: cell.underline,
                row: pos.row,
                col: pos.col,
                screen_col: cell.col,
                len: 1,
            });
        }
        if let Some(r) = run {
            self.placeholder_draw(store, row, &r, out);
        }
    }

    fn placeholder_draw(&self, store: &Store, row: usize, r: &Run, out: &mut Vec<ImageDraw>) {
        // Placement 0 means any virtual placement of the image; the latest wins.
        let Some(v) = store
            .virtuals
            .iter()
            .rev()
            .find(|v| v.image == r.image && (r.placement == 0 || v.id == r.placement))
        else {
            return;
        };
        let Some(image) = store.images.get(&v.image) else { return };
        let Some(pixels) = &image.pixels else { return };
        let cell = (self.cell.0 as f32, self.cell.1 as f32);
        let Some(fit) = placeholder::Fit::new(v.src, v.cols, v.rows, cell, MAX_CELLS) else { return };
        let Some((src, dst)) = fit.slice(r.row, r.col, r.len) else { return };
        out.push(ImageDraw {
            uid: image.uid,
            pixels: pixels.clone(),
            src,
            dst: [r.screen_col as f32 + dst[0], row as f32 + dst[1], dst[2], dst[3]],
            z: v.z,
        });
    }

    // Screen events.

    /// Lines `start..end` of the active screen scrolled up by `lines`.
    #[inline]
    pub fn scroll_up(&mut self, start: i32, end: i32, lines: usize, history: usize) {
        if self.idle() {
            return;
        }
        let store = self.store();
        let n = lines as i64;
        if start == 0 {
            store.scrolled += n;
            // Lines below the region stay where they are.
            let scrolled = store.scrolled;
            for p in &mut store.placements {
                if p.line - (scrolled - n) >= end as i64 {
                    p.line += n;
                }
            }
            if store.scrolled & 31 == 0 {
                self.prune(history);
            }
        } else {
            let scrolled = store.scrolled;
            store.placements.retain_mut(|p| {
                let top = p.line - scrolled;
                if top >= start as i64 && top < end as i64 {
                    p.line -= n;
                    return top - n + p.rows as i64 > start as i64;
                }
                true
            });
            self.free_orphans();
        }
    }

    /// Lines `start..end` of the active screen scrolled down by `lines`.
    pub fn scroll_down(&mut self, start: i32, end: i32, lines: usize) {
        if self.idle() {
            return;
        }
        let store = self.store();
        let scrolled = store.scrolled;
        store.placements.retain_mut(|p| {
            let top = p.line - scrolled;
            if top >= start as i64 && top < end as i64 {
                p.line += lines as i64;
                return top + (lines as i64) < end as i64;
            }
            true
        });
        self.free_orphans();
    }

    /// Forget placements that scrolled out of the history.
    fn prune(&mut self, history: usize) {
        let store = self.store();
        let scrolled = store.scrolled;
        store.placements.retain(|p| p.line - scrolled + p.rows as i64 > -(history as i64));
        self.free_orphans();
    }

    /// ED 2: placements touching the screen go away.
    pub fn clear_screen(&mut self, lines: usize) {
        let store = self.store();
        let scrolled = store.scrolled;
        store.placements.retain(|p| p.line - scrolled + p.rows as i64 <= 0 || p.line - scrolled >= lines as i64);
        self.free_orphans();
    }

    /// The whole screen content moved up by `positions` lines into history.
    pub fn scrolled_into_history(&mut self, positions: usize) {
        self.store().scrolled += positions as i64;
    }

    /// ED 3: placements entirely in the history go away.
    pub fn clear_history(&mut self) {
        let store = self.store();
        let scrolled = store.scrolled;
        store.placements.retain(|p| p.line - scrolled + p.rows as i64 > 0);
        self.free_orphans();
    }

    /// Content of a screen moved down by `delta` lines (resize).
    pub fn shift(&mut self, alt: bool, delta: i64) {
        for p in &mut self.stores[alt as usize].placements {
            p.line += delta;
        }
    }

    /// The alternate screen was entered (`true`) or left.
    pub fn set_alt(&mut self, alt: bool) {
        if alt && !self.alt {
            self.clear_store(true);
        }
        self.alt = alt;
    }

    /// Full reset (RIS).
    pub fn reset(&mut self) {
        self.clear_store(false);
        self.clear_store(true);
        self.alt = false;
        self.loading = None;
        self.apc = Apc::default();
    }

    fn clear_store(&mut self, alt: bool) {
        let store = &mut self.stores[alt as usize];
        let freed: usize = store.images.values().map(|i| i.bytes).sum();
        if !store.images.is_empty() {
            self.removed += 1;
        }
        store.images.clear();
        store.placements.clear();
        store.virtuals.clear();
        self.used -= freed;
    }

    // Images.

    fn remove_image(&mut self, alt: bool, id: u32) {
        let store = &mut self.stores[alt as usize];
        if let Some(image) = store.images.remove(&id) {
            self.used -= image.bytes;
            self.removed += 1;
            store.placements.retain(|p| p.image != id);
            store.virtuals.retain(|v| v.image != id);
        }
    }

    /// Frees images without id that have no placements left.
    fn free_orphans(&mut self) {
        let store = self.store();
        let orphans: Vec<u32> = store
            .images
            .values()
            .filter(|i| !i.client && !store.is_placed(i.id))
            .map(|i| i.id)
            .collect();
        for id in orphans {
            self.remove_image(self.alt, id);
        }
    }

    /// Makes room for `need` more bytes. Returns false if the budget is too small.
    fn evict(&mut self, need: usize) -> bool {
        if need > self.budget {
            return false;
        }
        while self.used + need > self.budget {
            let mut best: Option<((bool, u64), bool, u32)> = None;
            for (si, store) in self.stores.iter().enumerate() {
                let active = si == self.alt as usize;
                for image in store.images.values() {
                    // Images of virtual placements count as visible: whether
                    // placeholder cells show them is not known here.
                    let visible = active
                        && (store.placements.iter().any(|p| p.image == image.id && store.on_screen(p, self.lines))
                            || store.virtuals.iter().any(|v| v.image == image.id));
                    let key = (visible, image.used);
                    if best.as_ref().is_none_or(|b| key < b.0) {
                        best = Some((key, si == 1, image.id));
                    }
                }
            }
            match best {
                Some((_, alt, id)) => self.remove_image(alt, id),
                None => return false,
            }
        }
        true
    }

    // Replies.

    /// True while replies have to wait for a decode.
    pub fn replies_waiting(&self) -> bool {
        !self.replies.is_empty()
    }

    /// Queues a terminal reply behind pending image replies.
    pub fn queue_reply(&mut self, event: Event) {
        self.replies.push_back(Slot::Ready(Some(event)));
    }

    /// Next reply that may be sent now.
    pub fn pop_reply(&mut self) -> Option<Event> {
        while let Some(Slot::Ready(_)) = self.replies.front() {
            if let Some(Slot::Ready(event)) = self.replies.pop_front() {
                if event.is_some() {
                    return event;
                }
            }
        }
        None
    }

    fn reply(&mut self, keys: &str, quiet: u32, result: Result<(), String>) {
        if let Some(text) = reply_text(keys, quiet, &result) {
            self.replies.push_back(Slot::Ready(Some(Event::PtyWrite(text))));
        }
    }

    /// Takes finished decodes. Returns true if anything changed.
    pub fn poll(&mut self) -> bool {
        let Some(worker) = &self.worker else { return false };
        let mut done = Vec::new();
        while let Ok(result) = worker.done.try_recv() {
            done.push(result);
        }
        let changed = !done.is_empty();
        for (job, result) in done {
            let found = (0..2).find_map(|s| {
                self.stores[s].images.values().find(|i| i.job == job).map(|i| (s == 1, i.id))
            });
            let result = match (found, result) {
                (Some((alt, id)), Ok(pixels)) => {
                    let image = self.stores[alt as usize].images.get_mut(&id).unwrap();
                    if pixels.width == image.width && pixels.height == image.height {
                        image.pixels = Some(Arc::new(pixels));
                        image.job = 0;
                        Ok(())
                    } else {
                        self.remove_image(alt, id);
                        Err("EBADF:size changed while decoding".to_string())
                    }
                },
                (Some((alt, id)), Err(e)) => {
                    self.remove_image(alt, id);
                    Err(e)
                },
                // Deleted meanwhile; kitty would have replied before deleting.
                (None, result) => result.map(drop),
            };
            for slot in &mut self.replies {
                if let Slot::Pending { job: j, keys, quiet } = slot
                    && *j == job
                {
                    *slot = Slot::Ready(reply_text(keys, *quiet, &result).map(Event::PtyWrite));
                }
            }
        }
        changed
    }

    // Kitty protocol.

    pub fn apc_start(&mut self) {
        self.apc.mode = ApcMode::First;
        self.apc.control.clear();
        self.apc.cmd = None;
        self.apc.to_loading = false;
        self.apc.continuation = false;
        self.apc.payload.clear();
        self.apc.b64 = base64::Decoder::default();
        self.apc.overflow = false;
    }

    pub fn apc_put(&mut self, mut data: &[u8]) {
        if self.apc.mode == ApcMode::First {
            match data.split_first() {
                Some((b'G', rest)) => {
                    self.apc.mode = ApcMode::Control;
                    data = rest;
                },
                Some(_) => self.apc.mode = ApcMode::Ignore,
                None => return,
            }
        }
        if self.apc.mode == ApcMode::Control {
            match data.iter().position(|&b| b == b';') {
                Some(semi) => {
                    self.push_control(&data[..semi]);
                    self.begin_payload();
                    data = &data[semi + 1..];
                },
                None => {
                    self.push_control(data);
                    return;
                },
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
            } else if self.apc.b64.feed(data, &mut self.apc.payload, MAX_CONTROL).is_err() {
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
            let continuation = self.loading.as_ref().is_some_and(|l| is_continuation(cmd, &l.cmd));
            let direct = cmd.medium == b'd' && matches!(cmd.action, b't' | b'T' | b'q');
            self.apc.continuation = continuation;
            if continuation {
                self.apc.to_loading = true;
            } else if direct {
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

    /// The APC ended. Returns the cursor movement (columns, rows) to apply.
    pub fn apc_end(&mut self, terminated: bool, ctx: Ctx) -> Option<(u32, u32)> {
        let mode = std::mem::take(&mut self.apc.mode);
        if mode == ApcMode::Ignore || mode == ApcMode::First {
            return None;
        }
        if mode == ApcMode::Control {
            self.begin_payload();
        }
        let cmd = self.apc.cmd.take()?;
        if !terminated {
            if self.apc.to_loading {
                self.loading = None;
            }
            return None;
        }
        self.poll();
        self.lines = ctx.lines;
        let cmd = match cmd {
            Ok(cmd) => cmd,
            // Without readable keys there is no id to reply to.
            Err(_) => return None,
        };
        let before = self.fingerprint();
        let moved = self.execute(cmd, ctx);
        self.changed |= moved.is_some() || before != self.fingerprint();
        moved
    }

    fn execute(&mut self, cmd: Command, ctx: Ctx) -> Option<(u32, u32)> {
        match cmd.action {
            b't' | b'T' | b'q' => {
                if self.apc.to_loading {
                    let loading = self.loading.as_mut()?;
                    loading.cmd.more = cmd.more;
                    if self.apc.continuation && cmd.has(b'q') {
                        loading.cmd.quiet = cmd.quiet;
                    }
                    if loading.cmd.more {
                        return None;
                    }
                    let loading = self.loading.take()?;
                    let data = match loading.error {
                        Some(e) => Err(e),
                        None => Ok(loading.data),
                    };
                    self.transmit(loading.cmd, data, ctx)
                } else {
                    let data = if self.apc.overflow {
                        Err("EINVAL:file name too long".to_string())
                    } else {
                        read_medium(&cmd, &self.apc.payload, self.budget)
                    };
                    self.transmit(cmd, data, ctx)
                }
            },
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
                        let moved = self.place(id, &cmd, ctx);
                        self.reply(&keys, cmd.quiet, moved.as_ref().map(drop).map_err(Clone::clone));
                        moved.ok().flatten()
                    },
                    None => {
                        self.reply(&keys, cmd.quiet, Err("ENOENT:no such image".into()));
                        None
                    },
                }
            },
            b'd' => {
                self.delete(&cmd, ctx);
                None
            },
            _ => {
                let keys = cmd.reply_keys(cmd.id);
                self.reply(&keys, cmd.quiet, Err("EINVAL:unsupported action".into()));
                None
            },
        }
    }

    fn transmit(
        &mut self,
        cmd: Command,
        data: Result<Vec<u8>, String>,
        ctx: Ctx,
    ) -> Option<(u32, u32)> {
        let query = cmd.action == b'q';
        let id = if cmd.id != 0 || query || cmd.number == 0 {
            cmd.id
        } else {
            self.store().internal_id()
        };
        let keys = cmd.reply_keys(id);
        let prepared = data.and_then(|data| self.prepare(&cmd, data, query));
        let (width, height, ready) = match prepared {
            Ok(p) => p,
            Err(e) => {
                self.reply(&keys, cmd.quiet, Err(e));
                return None;
            },
        };
        if query {
            self.reply(&keys, cmd.quiet, Ok(()));
            return None;
        }
        let bytes = width as usize * height as usize * 4;
        let (client, id) = if id == 0 { (false, self.store().internal_id()) } else { (true, id) };
        self.remove_image(self.alt, id);
        if !self.evict(bytes) {
            self.reply(&keys, cmd.quiet, Err("ENOSPC:image larger than the memory budget".into()));
            return None;
        }
        if self.store().images.len() >= MAX_IMAGES {
            let oldest = self.store().images.values().min_by_key(|i| i.used).map(|i| i.id);
            if let Some(oldest) = oldest {
                self.remove_image(self.alt, oldest);
            }
        }
        self.tick += 1;
        let (pixels, job) = match ready {
            Ready::Now(pixels) => (Some(Arc::new(pixels)), 0),
            Ready::Later(format, data) => match self.submit(format, data) {
                Ok(job) => (None, job),
                Err(e) => {
                    self.reply(&keys, cmd.quiet, Err(e));
                    return None;
                },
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
            bytes,
            used: self.tick,
        };
        self.used += bytes;
        self.store().images.insert(id, image);

        let mut moved = None;
        let mut result = Ok(());
        if cmd.action == b'T' {
            match self.place(id, &cmd, ctx) {
                Ok(m) => moved = m,
                Err(e) => result = Err(e),
            }
        }
        if job != 0 && result.is_ok() && client {
            self.replies.push_back(Slot::Pending { job, keys, quiet: cmd.quiet });
        } else if client {
            self.reply(&keys, cmd.quiet, result);
        }
        if !client && cmd.action != b'T' {
            self.free_orphans();
        }
        moved
    }

    /// Validates and decodes (or schedules decoding of) transmitted data.
    fn prepare(&mut self, cmd: &Command, data: Vec<u8>, query: bool) -> Result<(u32, u32, Ready), String> {
        let raw_bpp = match cmd.format {
            24 => Some(3),
            32 => Some(4),
            100 => None,
            f => return Err(format!("EINVAL:unknown format {f}")),
        };
        let data = match cmd.compression {
            0 => data,
            b'z' => {
                let limit = match raw_bpp {
                    Some(bpp) => decode::checked_size(cmd.width, cmd.height)? / 4 * bpp,
                    None => self.budget,
                };
                decode::inflate(&data, limit)?
            },
            c => return Err(format!("EINVAL:unknown compression {}", c as char)),
        };
        if data.is_empty() {
            return Err("ENODATA:no image data".into());
        }
        match raw_bpp {
            Some(bpp) => {
                let pixels = decode::raw(&data, cmd.width, cmd.height, bpp)?;
                Ok((pixels.width, pixels.height, Ready::Now(pixels)))
            },
            None => {
                if decode::sniff(&data) != Some(Format::Png) {
                    return Err("EBADF:not a PNG".into());
                }
                self.prepare_encoded(Format::Png, data, query)
            },
        }
    }

    fn prepare_encoded(
        &mut self,
        format: Format,
        data: Vec<u8>,
        sync: bool,
    ) -> Result<(u32, u32, Ready), String> {
        let (w, h) = decode::dimensions(format, &data)?;
        if !sync && self.waker.is_some() && w as u64 * h as u64 > ASYNC_PIXELS {
            return Ok((w, h, Ready::Later(format, data)));
        }
        let pixels = decode::decode(format, &data)?;
        Ok((pixels.width, pixels.height, Ready::Now(pixels)))
    }

    fn submit(&mut self, format: Format, data: Vec<u8>) -> Result<u64, String> {
        if self.worker.is_none() {
            let waker = self.waker.clone().ok_or("EINVAL:no decoder")?;
            self.worker = Some(Worker::spawn(waker).ok_or("EINVAL:cannot start decoder")?);
        }
        self.next_job += 1;
        let id = self.next_job;
        let worker = self.worker.as_ref().unwrap();
        worker.jobs.send(Job { id, format, data }).map_err(|_| "EINVAL:decoder stopped")?;
        Ok(id)
    }

    /// Puts image `id` at the cursor. Returns the cursor movement.
    fn place(&mut self, id: u32, cmd: &Command, ctx: Ctx) -> Result<Option<(u32, u32)>, String> {
        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let image = self.store().images.get(&id).ok_or("ENOENT:no such image")?;
        let (iw, ih) = (image.width, image.height);
        let x = cmd.src_x.min(iw);
        let y = cmd.src_y.min(ih);
        let sw = if cmd.src_w == 0 { iw - x } else { cmd.src_w.min(iw - x) };
        let sh = if cmd.src_h == 0 { ih - y } else { cmd.src_h.min(ih - y) };
        if sw == 0 || sh == 0 {
            return Err("EINVAL:empty source rectangle".into());
        }
        let (cols, rows) = (cmd.cols.min(MAX_CELLS), cmd.rows.min(MAX_CELLS));
        let src = [x as f32, y as f32, sw as f32, sh as f32];
        if cmd.unicode != 0 {
            // Shown only through placeholder cells: not at the cursor, and
            // the cursor stays where it is.
            self.add_virtual(Virtual { image: id, id: cmd.placement, cols, rows, src, z: cmd.z });
            return Ok(None);
        }
        let (dw, dh) = match (cols, rows) {
            (0, 0) => (sw as f32, sh as f32),
            (c, 0) => (c as f32 * cw, c as f32 * cw * sh as f32 / sw as f32),
            (0, r) => (r as f32 * ch * sw as f32 / sh as f32, r as f32 * ch),
            (c, r) => (c as f32 * cw, r as f32 * ch),
        };
        let x_off = (cmd.x_off as f32).min(cw - 1.0);
        let y_off = (cmd.y_off as f32).min(ch - 1.0);
        let moved = self.add_placement(id, cmd.placement, src, (dw, dh), (x_off, y_off), (cols, rows), cmd.z, ctx);
        Ok((cmd.cursor_movement != 1).then_some(moved))
    }

    fn add_virtual(&mut self, v: Virtual) {
        self.tick += 1;
        let tick = self.tick;
        let store = self.store();
        // A new placement with the same id replaces the old one, as for
        // ordinary placements; id 0 too, so that repeating the command does
        // not pile up placements.
        store.virtuals.retain(|old| !(old.image == v.image && old.id == v.id));
        if store.virtuals.len() >= MAX_PLACEMENTS {
            store.virtuals.remove(0);
        }
        if let Some(image) = store.images.get_mut(&v.image) {
            image.used = tick;
        }
        store.virtuals.push(v);
    }

    /// Adds a placement of `dw` x `dh` pixels; returns the cells it covers.
    #[allow(clippy::too_many_arguments)]
    fn add_placement(
        &mut self,
        image: u32,
        id: u32,
        src: [f32; 4],
        (dw, dh): (f32, f32),
        (x_off, y_off): (f32, f32),
        (cols, rows): (u32, u32),
        z: i32,
        ctx: Ctx,
    ) -> (u32, u32) {
        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let cells = |n: u32, len: f32, cell: f32| {
            if n != 0 { n } else { ((len / cell).ceil() as u32).clamp(1, MAX_CELLS) }
        };
        let cols = cells(cols, x_off + dw, cw);
        let rows = cells(rows, y_off + dh, ch);
        self.tick += 1;
        let tick = self.tick;
        let store = self.store();
        if id != 0 {
            store.placements.retain(|p| !(p.image == image && p.id == id));
        }
        if store.placements.len() >= MAX_PLACEMENTS {
            store.placements.remove(0);
        }
        let line = ctx.line as i64 + store.scrolled;
        store.placements.push(Placement {
            image,
            id,
            line,
            col: ctx.col as u32,
            x_off: x_off / cw,
            y_off: y_off / ch,
            w: (dw / cw).min(MAX_CELLS as f32),
            h: (dh / ch).min(MAX_CELLS as f32),
            src,
            cols,
            rows,
            z,
        });
        if let Some(image) = store.images.get_mut(&image) {
            image.used = tick;
        }
        (cols, rows)
    }

    fn delete(&mut self, cmd: &Command, ctx: Ctx) {
        let what = cmd.delete;
        let free = what.is_ascii_uppercase();
        let alt = self.alt;
        let store = &mut self.stores[alt as usize];
        let scrolled = store.scrolled;
        let lines = ctx.lines;
        let covers = |p: &Placement, col: i64, row: i64| {
            let top = p.line - scrolled;
            col >= p.col as i64 && col < (p.col + p.cols) as i64 && row >= top && row < top + p.rows as i64
        };
        let (cx, cy) = (cmd.src_x as i64 - 1, cmd.src_y as i64 - 1);
        let mut targets: Vec<u32> = Vec::new();
        match what.to_ascii_lowercase() {
            b'a' => store.placements.retain(|p| !store_on_screen(scrolled, p, lines)),
            // Only deletes by image id, number or id range reach virtual
            // placements: the others select by screen position, which
            // virtual placements do not have.
            b'i' => {
                targets.push(cmd.id);
                let hit = |image: u32, id: u32| image == cmd.id && (cmd.placement == 0 || id == cmd.placement);
                store.placements.retain(|p| !hit(p.image, p.id));
                store.virtuals.retain(|v| !hit(v.image, v.id));
            },
            b'n' => {
                if let Some(image) = store.by_number(cmd.number) {
                    targets.push(image);
                    let hit = |i: u32, id: u32| i == image && (cmd.placement == 0 || id == cmd.placement);
                    store.placements.retain(|p| !hit(p.image, p.id));
                    store.virtuals.retain(|v| !hit(v.image, v.id));
                }
            },
            b'c' => store.placements.retain(|p| !covers(p, ctx.col as i64, ctx.line as i64)),
            b'p' => store.placements.retain(|p| !covers(p, cx, cy)),
            b'q' => store.placements.retain(|p| !(covers(p, cx, cy) && p.z == cmd.z)),
            b'x' => store.placements.retain(|p| !(cx >= p.col as i64 && cx < (p.col + p.cols) as i64)),
            b'y' => store.placements.retain(|p| {
                let top = p.line - scrolled;
                !(cy >= top && cy < top + p.rows as i64)
            }),
            b'z' => store.placements.retain(|p| p.z != cmd.z),
            b'r' => {
                let range = cmd.src_x..=cmd.src_y;
                targets.extend(store.images.keys().filter(|id| range.contains(id)));
                store.placements.retain(|p| !range.contains(&p.image));
                store.virtuals.retain(|v| !range.contains(&v.image));
            },
            _ => return,
        }
        if free {
            let store = &self.stores[alt as usize];
            let unplaced: Vec<u32> = store
                .images
                .values()
                .filter(|i| !store.is_placed(i.id))
                .filter(|i| targets.is_empty() || targets.contains(&i.id))
                .map(|i| i.id)
                .collect();
            for id in unplaced {
                self.remove_image(alt, id);
            }
        }
        self.free_orphans();
    }

    // iTerm2.

    /// `OSC 1337 ; File = args : data`. Returns the cursor movement.
    pub fn iterm_file(&mut self, args: &[u8], data: &[u8], ctx: Ctx) -> Option<(u32, u32)> {
        self.lines = ctx.lines;
        let args = iterm::Args::parse(args);
        if !args.inline {
            return None;
        }
        let data = base64::decode(data, self.budget).ok()?;
        if args.size.is_some_and(|s| s != data.len()) && args.size != Some(0) {
            // A size mismatch means the transfer was damaged.
            return None;
        }
        let format = decode::sniff(&data)?;
        let (iw, ih, ready) = self.prepare_encoded(format, data, false).ok()?;
        let bytes = iw as usize * ih as usize * 4;
        if !self.evict(bytes) {
            return None;
        }
        let (pixels, job) = match ready {
            Ready::Now(pixels) => (Some(Arc::new(pixels)), 0),
            Ready::Later(format, data) => (None, self.submit(format, data).ok()?),
        };
        self.tick += 1;
        let id = self.store().internal_id();
        let image = Image {
            id,
            client: false,
            number: 0,
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            width: iw,
            height: ih,
            pixels,
            job,
            bytes,
            used: self.tick,
        };
        self.used += bytes;
        if self.store().images.len() >= MAX_IMAGES {
            let oldest = self.store().images.values().min_by_key(|i| i.used).map(|i| i.id);
            if let Some(oldest) = oldest {
                self.remove_image(self.alt, oldest);
            }
        }
        self.store().images.insert(id, image);

        let (cw, ch) = (self.cell.0 as f32, self.cell.1 as f32);
        let (screen_w, screen_h) = (ctx.cols as f32 * cw, ctx.lines as f32 * ch);
        let (iwf, ihf) = (iw as f32, ih as f32);
        let w = args.width.px(cw, screen_w);
        let h = args.height.px(ch, screen_h);
        let (dw, dh) = match (w, h) {
            (None, None) => {
                let scale = (screen_w / iwf).min(1.0);
                (iwf * scale, ihf * scale)
            },
            (Some(w), None) => (w, w * ihf / iwf),
            (None, Some(h)) => (h * iwf / ihf, h),
            (Some(w), Some(h)) if args.preserve_aspect => {
                let scale = (w / iwf).min(h / ihf);
                (iwf * scale, ihf * scale)
            },
            (Some(w), Some(h)) => (w, h),
        };
        let (dw, dh) = (dw.clamp(1.0, MAX_CELLS as f32 * cw), dh.clamp(1.0, MAX_CELLS as f32 * ch));
        let src = [0.0, 0.0, iwf, ihf];
        self.changed = true;
        Some(self.add_placement(id, 0, src, (dw, dh), (0.0, 0.0), (0, 0), 0, ctx))
    }
}

/// Consecutive placeholder cells showing consecutive columns of one image row.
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

fn store_on_screen(scrolled: i64, p: &Placement, lines: usize) -> bool {
    let top = p.line - scrolled;
    top < lines as i64 && top + p.rows as i64 > 0
}

/// Whether `cmd` continues the chunked transmission started by `first`.
fn is_continuation(cmd: &Command, first: &Command) -> bool {
    !cmd.has(b'a')
        && !cmd.has(b'f')
        && !cmd.has(b't')
        && (cmd.id == 0 || cmd.id == first.id)
        && (cmd.number == 0 || cmd.number == first.number)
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

/// Reads image data named by the payload of a file, temporary file or shared
/// memory transmission.
fn read_medium(cmd: &Command, name: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let name = std::str::from_utf8(name).map_err(|_| "EINVAL:bad file name")?;
    if name.is_empty() || name.contains('\0') {
        return Err("EINVAL:bad file name".into());
    }
    let want = if cmd.size == 0 { limit } else { (cmd.size as usize).min(limit) };
    let offset = cmd.offset as u64;
    match cmd.medium {
        b'f' => read_file(Path::new(name), offset, want, limit),
        b't' => {
            let path = Path::new(name);
            if !name.contains("tty-graphics-protocol") || !in_temp_dir(path) {
                return Err("EPERM:not a temporary file".into());
            }
            let result = read_file(path, offset, want, limit);
            let _ = std::fs::remove_file(path);
            result
        },
        b's' => shm::read(name, offset, want, limit),
        m => Err(format!("EINVAL:unknown transmission medium {}", m as char)),
    }
}

fn read_file(path: &Path, offset: u64, want: usize, limit: usize) -> Result<Vec<u8>, String> {
    use std::io::{Read, Seek, SeekFrom};
    let denied = ["/proc", "/sys", "/dev"];
    let canonical = path.canonicalize().map_err(|e| format!("EBADF:{e}"))?;
    if denied.iter().any(|d| canonical.starts_with(d)) {
        return Err("EPERM:not a regular file".into());
    }
    // Checked before opening so that FIFOs and devices never block the parser.
    let meta = std::fs::metadata(&canonical).map_err(|e| format!("EBADF:{e}"))?;
    if !meta.is_file() {
        return Err("EPERM:not a regular file".into());
    }
    if meta.len() > offset + limit as u64 && want == limit {
        return Err("EFBIG:file too large".into());
    }
    let mut file = std::fs::File::open(&canonical).map_err(|e| format!("EBADF:{e}"))?;
    file.seek(SeekFrom::Start(offset)).map_err(|e| format!("EBADF:{e}"))?;
    let mut data = Vec::new();
    file.take(want as u64).read_to_end(&mut data).map_err(|e| format!("EBADF:{e}"))?;
    Ok(data)
}

fn temp_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![std::env::temp_dir(), PathBuf::from("/tmp"), PathBuf::from("/var/tmp"), PathBuf::from("/dev/shm")];
    if let Some(dir) = std::env::var_os("TMPDIR") {
        dirs.push(PathBuf::from(dir));
    }
    dirs.into_iter().filter_map(|d| d.canonicalize().ok()).collect()
}

fn in_temp_dir(path: &Path) -> bool {
    let Ok(canonical) = path.canonicalize() else { return false };
    let Some(parent) = canonical.parent() else { return false };
    temp_dirs().iter().any(|d| parent.starts_with(d))
}

mod shm {
    use std::ffi::CString;

    /// Reads and unlinks a POSIX shared memory object.
    pub fn read(name: &str, offset: u64, want: usize, limit: usize) -> Result<Vec<u8>, String> {
        let cname = CString::new(name).map_err(|_| "EINVAL:bad name")?;
        // SAFETY: `cname` is a valid NUL-terminated string; the call has no other
        // preconditions.
        let fd = unsafe { libc::shm_open(cname.as_ptr(), libc::O_RDONLY) };
        if fd < 0 {
            return Err(format!("EBADF:{}", std::io::Error::last_os_error()));
        }
        let result = read_fd(fd, offset, want, limit);
        // SAFETY: `fd` was opened above and is not used after this; unlinking a
        // name has no memory safety preconditions.
        unsafe {
            libc::close(fd);
            libc::shm_unlink(cname.as_ptr());
        }
        result
    }

    fn read_fd(fd: libc::c_int, offset: u64, want: usize, limit: usize) -> Result<Vec<u8>, String> {
        // SAFETY: `stat` is plain data, so all zeroes is a valid value.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: `fd` is open and `st` is a valid, writable stat buffer.
        if unsafe { libc::fstat(fd, &mut st) } != 0 {
            return Err(format!("EBADF:{}", std::io::Error::last_os_error()));
        }
        let size = st.st_size.max(0) as u64;
        if offset >= size {
            return Err("ENODATA:offset past end".into());
        }
        let len = ((size - offset) as usize).min(want);
        if len > limit {
            return Err("EFBIG:shared memory too large".into());
        }
        let total = offset as usize + len;
        // SAFETY: mapping `total` bytes of an open descriptor read-only; the result
        // is checked against MAP_FAILED before use.
        let ptr = unsafe {
            libc::mmap(std::ptr::null_mut(), total, libc::PROT_READ, libc::MAP_SHARED, fd, 0)
        };
        if ptr == libc::MAP_FAILED {
            return Err(format!("EBADF:{}", std::io::Error::last_os_error()));
        }
        // SAFETY: the mapping is `total` bytes long and readable; the slice is
        // copied out before the mapping is removed.
        let data = unsafe { std::slice::from_raw_parts((ptr as *const u8).add(offset as usize), len) }.to_vec();
        // SAFETY: `ptr` and `total` are exactly what mmap returned and was given.
        unsafe { libc::munmap(ptr, total) };
        Ok(data)
    }
}

pub mod iterm {
    /// A width or height from iTerm2's arguments.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Size {
        Auto,
        Cells(f32),
        Px(f32),
        Percent(f32),
    }

    impl Size {
        fn parse(v: &str) -> Self {
            let num = |s: &str| s.trim().parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0);
            if let Some(px) = v.strip_suffix("px") {
                num(px).map_or(Size::Auto, Size::Px)
            } else if let Some(p) = v.strip_suffix('%') {
                num(p).map_or(Size::Auto, Size::Percent)
            } else {
                num(v).map_or(Size::Auto, Size::Cells)
            }
        }

        /// In pixels, given the cell size and the screen size along this axis.
        pub fn px(self, cell: f32, screen: f32) -> Option<f32> {
            match self {
                Size::Auto => None,
                Size::Cells(n) => Some(n * cell),
                Size::Px(n) => Some(n),
                Size::Percent(p) => Some(screen * p.min(100.0) / 100.0),
            }
        }
    }

    #[derive(Debug)]
    pub struct Args {
        pub inline: bool,
        pub size: Option<usize>,
        pub width: Size,
        pub height: Size,
        pub preserve_aspect: bool,
    }

    impl Args {
        pub fn parse(args: &[u8]) -> Self {
            let mut out = Args {
                inline: false,
                size: None,
                width: Size::Auto,
                height: Size::Auto,
                preserve_aspect: true,
            };
            let text = String::from_utf8_lossy(args);
            for item in text.split(';') {
                let Some((key, value)) = item.split_once('=') else { continue };
                match key.trim() {
                    "inline" => out.inline = value.trim() == "1",
                    "size" => out.size = value.trim().parse().ok(),
                    "width" => out.width = Size::parse(value.trim()),
                    "height" => out.height = Size::parse(value.trim()),
                    "preserveAspectRatio" => out.preserve_aspect = value.trim() != "0",
                    _ => {},
                }
            }
            out
        }
    }

}
