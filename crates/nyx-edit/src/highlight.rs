//! Incremental syntax highlighting on top of syntect.
//!
//! Each line keeps the parse state at its start and its spans. After an edit the
//! lines from the edit on are parsed again, until the state at the start of a line
//! equals the one cached there; the rest of the cache stays.
//!
//! Equal start states are kept once and spans packed small, so the cache
//! costs tens of bytes a line. The lines a frame needs are parsed on the
//! caller's thread; the rest of the file, and long lines, on a thread of the
//! highlighter's own, so a slow parse never holds up a keystroke.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Once, OnceLock};
use std::time::{Duration, Instant};

use ropey::{Rope, RopeSlice};
use syntect::highlighting::{
    Color, FontStyle, HighlightState, Highlighter as ThemeHighlighter, RangedHighlightIterator,
    ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
};
use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

use crate::lang::Language;

/// Files larger than this are never highlighted.
pub const MAX_FILE_BYTES: usize = 5 * 1024 * 1024;
/// Lines longer than this are shown unstyled.
pub const MAX_LINE_BYTES: usize = 5000;
/// Time `spans` may spend in one frame parsing lines to reach the asked
/// ones; the rest is left to `work`.
pub const CATCH_UP: Duration = Duration::from_millis(4);
/// Once `spans` gave up, it tries again when `work` has come this many
/// lines from the asked line.
pub const NEAR: usize = 500;
/// During a frame, a line whose last parse took longer than this, or one
/// longer than `PROBE` bytes not parsed yet, is left to `work`, between
/// keystrokes; until then `spans` gives its colours from before.
pub const DEFER_LINE: Duration = Duration::from_millis(4);
/// A line whose parse took longer than `SLOW_LINE` twice in a row (the
/// first parse of a grammar's rule also compiles its patterns) is shown
/// unstyled. So is a line longer than `PROBE` bytes whose first `PROBE`
/// bytes take so long that the whole line would take over `PROBE_LIMIT`:
/// a rough guess, as some grammars cost more at the start of a line, but
/// it spares the worst lines a first parse.
pub const SLOW_LINE: Duration = Duration::from_millis(25);
pub const PROBE: usize = 256;
pub const PROBE_LIMIT: Duration = Duration::from_millis(150);
const SLOW: u8 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// None is the terminal's default text colour.
    pub fg: Option<[u8; 3]>,
    pub bold: bool,
    pub italic: bool,
}

/// A styled byte range of a line, line ending excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

// Palette.
const VIOLET: u32 = 0xB79CFF;
const MINT: u32 = 0x7FD6B0;
const TEAL: u32 = 0x7FE3E0;
const ORANGE: u32 = 0xFF9E64;
const YELLOW: u32 = 0xF0C674;
const BLUE: u32 = 0x7FB2FF;
const MUTED: u32 = 0x8D93A3;
const CORAL: u32 = 0xFF8B7A;

#[derive(Clone, Copy)]
enum Fg {
    /// Keep the colour of the enclosing scope.
    Inherit,
    /// Back to the default text colour.
    Default,
    Rgb(u32),
}

use Fg::{Default as Plain, Inherit, Rgb};

/// Scope selectors and their look. The more specific selector wins, as in any syntect theme.
const RULES: &[(&str, Fg, bool, bool)] = &[
    // Keywords, storage, control.
    (
        "keyword, storage, keyword.declaration, variable.language",
        Rgb(VIOLET),
        false,
        false,
    ),
    // Operators read as plain text, word operators as keywords.
    (
        "keyword.operator, punctuation.separator.annotation, keyword.operator.type",
        Plain,
        false,
        false,
    ),
    (
        "keyword.operator.word, keyword.operator.new, keyword.operator.expression, keyword.operator.logical.python, \
         keyword.operator.wordlike, keyword.operator.sizeof, keyword.operator.delete, keyword.operator.alignof, \
         keyword.operator.cast, keyword.operator.of, keyword.operator.in",
        Rgb(VIOLET),
        false,
        false,
    ),
    // Types: storage.type names a type only in grammars that keep keywords apart.
    (
        "entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.name.union, \
         entity.name.trait, entity.name.interface, entity.name.impl, entity.other.inherited-class, \
         support.type, support.class, storage.type.primitive, storage.type.go, entity.name.table, \
         storage.type.object, storage.type.generic, storage.type.cs, storage.type.built-in",
        Rgb(YELLOW),
        false,
        false,
    ),
    ("storage.type.keyword", Rgb(VIOLET), false, false),
    // Functions and macros.
    (
        "entity.name.function, support.function, variable.function, support.macro, entity.name.macro, \
         meta.function-call.identifier, support.type.property-name",
        Rgb(BLUE),
        false,
        false,
    ),
    // Literals.
    ("string, markup.raw", Rgb(MINT), false, false),
    (
        "constant.character.escape, constant.other.placeholder, string.regexp, source.regexp, \
         string.regexp keyword, string.regexp constant.character, string.regexp constant.other, string.regexp punctuation, \
         source.regexp keyword, source.regexp constant.character, source.regexp constant.other, source.regexp punctuation",
        Rgb(TEAL),
        false,
        false,
    ),
    (
        "constant.numeric, constant.language, constant.character, constant.other, support.constant, \
         keyword.other.unit, entity.name.constant, variable.other.constant.rust",
        Rgb(ORANGE),
        false,
        false,
    ),
    // Code inside strings and fences goes back to normal colours.
    (
        "meta.template.expression, meta.interpolation, meta.embedded, string meta.embedded, \
         markup.raw.code-fence source, markup.raw.block source, meta.string.interpolation",
        Plain,
        false,
        false,
    ),
    // Comments last among the plain ones, so they win at equal depth.
    (
        "comment, punctuation.definition.comment",
        Rgb(MUTED),
        false,
        true,
    ),
    // Markup.
    (
        "markup.heading, entity.name.section, punctuation.definition.heading",
        Rgb(BLUE),
        true,
        false,
    ),
    ("markup.bold", Inherit, true, false),
    ("markup.italic", Inherit, false, true),
    (
        "markup.bold markup.italic, markup.italic markup.bold",
        Inherit,
        true,
        true,
    ),
    (
        "markup.underline.link, meta.link, string.other.link, constant.other.reference.link, meta.image",
        Rgb(BLUE),
        false,
        false,
    ),
    (
        "punctuation.definition.list_item, markup.list.numbered.bullet, punctuation.definition.list.begin, \
         punctuation.definition.list",
        Rgb(VIOLET),
        false,
        false,
    ),
    ("markup.quote", Rgb(MUTED), false, true),
    // Tags and attributes.
    ("entity.name.tag", Rgb(VIOLET), false, false),
    ("entity.other.attribute-name", Rgb(YELLOW), false, false),
    // Keys in data files.
    (
        "entity.name.tag.yaml, entity.name.tag.toml, meta.mapping.key string, entity.name.key, meta.mapping.key.toml",
        Rgb(BLUE),
        false,
        false,
    ),
    // Diffs.
    ("markup.inserted", Rgb(MINT), false, false),
    ("markup.deleted", Rgb(CORAL), false, false),
    ("markup.changed", Rgb(ORANGE), false, false),
    (
        "meta.diff, meta.header.from-file.diff, meta.header.to-file.diff, meta.range.unified.diff",
        Rgb(VIOLET),
        false,
        false,
    ),
];

/// Foreground of unstyled text. Spans never carry it; it comes back as `fg: None`.
const DEFAULT_FG: Color = Color {
    r: 0xD8,
    g: 0xDE,
    b: 0xE9,
    a: 0xFF,
};

fn rgb(c: u32) -> Color {
    Color {
        r: (c >> 16) as u8,
        g: (c >> 8) as u8,
        b: c as u8,
        a: 0xFF,
    }
}

/// The theme built from `RULES`. It has no background colours.
pub fn theme() -> Theme {
    let scopes = RULES
        .iter()
        .map(|&(sel, fg, bold, italic)| {
            let mut font = FontStyle::empty();
            if bold {
                font |= FontStyle::BOLD;
            }
            if italic {
                font |= FontStyle::ITALIC;
            }
            ThemeItem {
                scope: ScopeSelectors::from_str(sel).expect("scope selector"),
                style: StyleModifier {
                    foreground: match fg {
                        Inherit => None,
                        Plain => Some(DEFAULT_FG),
                        Rgb(c) => Some(rgb(c)),
                    },
                    background: None,
                    font_style: Some(font),
                },
            }
        })
        .collect();
    Theme {
        name: Some("NyX".into()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(DEFAULT_FG),
            ..ThemeSettings::default()
        },
        scopes,
    }
}

struct Shared {
    set: SyntaxSet,
    theme: Theme,
}

static SHARED: OnceLock<Shared> = OnceLock::new();
static LOADER: Once = Once::new();

fn load() -> Shared {
    Shared {
        set: two_face::syntax::extra_newlines(),
        theme: theme(),
    }
}

/// Loads the set if needed and the contexts of one syntax, which syntect loads on first use.
fn warm(name: &str) {
    let shared = SHARED.get_or_init(load);
    if let Some(syntax) = shared.set.find_syntax_by_name(name) {
        let _ = ParseState::new(syntax).parse_line("\n", &shared.set);
    }
}

/// Starts loading the syntax set in the background, if it has not started yet.
/// Optional: a highlighter starts it anyway.
pub fn preload() {
    LOADER.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("syntax-load".into())
            .spawn(|| {
                SHARED.get_or_init(load);
            });
        if spawned.is_err() {
            SHARED.get_or_init(load);
        }
    });
}

type State = (ParseState, HighlightState);

/// What is ready once the syntax set has loaded.
struct Engine {
    shared: &'static Shared,
    syntax: &'static SyntaxReference,
    hl: ThemeHighlighter<'static>,
    initial: Arc<State>,
}

impl Engine {
    fn new(shared: &'static Shared, syntax: &'static SyntaxReference) -> Engine {
        let hl = ThemeHighlighter::new(&shared.theme);
        let initial = Arc::new((ParseState::new(syntax), HighlightState::new(&hl, ScopeStack::new())));
        Engine { shared, syntax, hl, initial }
    }

    fn set(&self) -> &'static SyntaxSet {
        &self.shared.set
    }
}

/// A span as the cache keeps it. Lines longer than `MAX_LINE_BYTES` have
/// none, so offsets fit in 16 bits; the style is an index in `styles`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Packed {
    start: u16,
    end: u16,
    style: u16,
}

const _: () = assert!(MAX_LINE_BYTES < u16::MAX as usize);

#[derive(Default)]
struct Entry {
    /// Parse state at the start of the line. Equal states share one
    /// allocation (see `intern`).
    start: Option<Arc<State>>,
    /// Spans last computed for the line; kept when stale, to tell whether colours changed.
    spans: Option<Box<[Packed]>>,
    /// `spans` were computed from `start` and the line's current text.
    ok: bool,
    /// Parses in a row that took longer than `SLOW_LINE`; at `SLOW` the
    /// line is shown unstyled and its start state passed on. Kept while
    /// the line is edited.
    slow: u8,
    /// Its last parse took longer than `DEFER_LINE`. Kept while the line
    /// is edited.
    defer: bool,
}

/// One line parsed: its spans, the state after it, and what the parse cost said.
struct Parsed {
    spans: Vec<Span>,
    end: Arc<State>,
    slow: u8,
    defer: bool,
}

/// Lines a job for the parsing thread covers at most.
const JOB_LINES: usize = 4096;
/// The parsing thread sends what it has after this long, or this many lines.
const PART: Duration = Duration::from_millis(2);
const PART_LINES: usize = 512;

/// Parse lines `from..` of `rope` from `start`, one `slow` count a line.
struct Job {
    round: u64,
    rope: Rope,
    from: usize,
    start: Arc<State>,
    slow: Vec<u8>,
}

/// Lines `from..` of a job, each with the state it was parsed from.
struct Done {
    round: u64,
    from: usize,
    parsed: Vec<(Arc<State>, Parsed)>,
    /// The job's last part.
    last: bool,
}

/// The thread that colours the file in the background, so that no parse
/// keeps a keystroke waiting. Jobs of an old generation are dropped.
struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
    /// Generation of the current job; the thread stops a job once it changes.
    round: Arc<AtomicU64>,
    /// A job of the current generation has not sent its last part.
    busy: bool,
    /// The end of the lines the job covers.
    end: usize,
}

impl Worker {
    fn spawn(shared: &'static Shared, syntax: &'static SyntaxReference) -> Option<Worker> {
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, done) = mpsc::channel::<Done>();
        let round = Arc::new(AtomicU64::new(0));
        let current = round.clone();
        std::thread::Builder::new()
            .name("highlight".into())
            .spawn(move || serve(shared, syntax, rx, tx, current))
            .ok()?;
        Some(Worker { jobs, done, round, busy: false, end: 0 })
    }

    fn current(&self) -> u64 {
        self.round.load(Ordering::Relaxed)
    }

    /// Drops the job under way, if any, and what it sent that is not taken in yet.
    fn cancel(&mut self) {
        self.round.fetch_add(1, Ordering::AcqRel);
        self.busy = false;
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Stops the job under way; the thread ends once `jobs` is gone.
        self.round.store(u64::MAX, Ordering::Release);
    }
}

fn serve(shared: &'static Shared, syntax: &'static SyntaxReference, jobs: Receiver<Job>, done: Sender<Done>, round: Arc<AtomicU64>) {
    let engine = Engine::new(shared, syntax);
    let mut buf = String::new();
    while let Ok(mut job) = jobs.recv() {
        // Only the newest job matters.
        while let Ok(newer) = jobs.try_recv() {
            job = newer;
        }
        let current = || round.load(Ordering::Acquire) == job.round;
        let n = job.slow.len().min(job.rope.len_lines().saturating_sub(job.from));
        let mut state = job.start.clone();
        let mut part = Vec::new();
        let mut from = job.from;
        let mut t = Instant::now();
        let mut k = 0;
        while k < n && current() {
            let p = parse(&engine, &mut buf, &state, job.rope.line(job.from + k), job.slow[k]);
            let next = p.end.clone();
            part.push((state, p));
            state = next;
            k += 1;
            if k == n || t.elapsed() >= PART || part.len() >= PART_LINES {
                let last = k == n;
                if done.send(Done { round: job.round, from, parsed: std::mem::take(&mut part), last }).is_err() {
                    return;
                }
                from = job.from + k;
                t = Instant::now();
            }
        }
        if n == 0 && current() && done.send(Done { round: job.round, from, parsed: Vec::new(), last: true }).is_err() {
            return;
        }
    }
}

/// Highlights one buffer.
///
/// Cache invariants: lines below `valid` are correct; the start state of line `valid`
/// is correct. Above `valid`, for two neighbouring lines where the first is `ok` and the
/// second has a start state, that state is the end state of the first.
///
/// `spans` parses on the caller's thread, within a frame's time; `work`
/// hands the rest to a thread of its own and takes in what it parsed.
pub struct Highlighter {
    lang: &'static Language,
    enabled: bool,
    /// Set by the loading thread once this language can be parsed without delay.
    warmed: Arc<AtomicBool>,
    engine: Option<Engine>,
    lines: Vec<Entry>,
    valid: usize,
    /// `spans` gave up catching up to this line (the nearest asked since);
    /// it waits until `work` comes near it.
    stalled: Option<usize>,
    /// Inside a frame (`begin_frame`), when its time for catching up ends.
    frame: Option<Option<Instant>>,
    dirty: Option<Range<usize>>,
    buf: String,
    /// The styles spans use; `Packed::style` indexes it.
    styles: Vec<Style>,
    /// The spans `spans` last handed out.
    out: Vec<Span>,
    /// Start states, by a hash of their scopes, so equal ones are kept once.
    states: HashMap<u64, Vec<Arc<State>>>,
    interned: usize,
    prune_at: usize,
    worker: Option<Worker>,
    /// The parsing thread could not start (or went away): `work` parses here.
    alone: bool,
}

impl Highlighter {
    /// Returns at once. The syntax set, and this language's part of it, load in a
    /// background thread; `ready` tells when they are in.
    pub fn new(lang: &'static Language, bytes: usize) -> Self {
        let warmed = Arc::new(AtomicBool::new(false));
        let enabled = bytes <= MAX_FILE_BYTES && lang.syntax.is_some();
        if let (true, Some(name)) = (enabled, lang.syntax) {
            let flag = warmed.clone();
            let spawned = std::thread::Builder::new()
                .name("syntax-load".into())
                .spawn(move || {
                    warm(name);
                    flag.store(true, Ordering::Release);
                });
            if spawned.is_err() {
                warm(name);
                warmed.store(true, Ordering::Release);
            }
        }
        Highlighter {
            lang,
            enabled,
            warmed,
            engine: None,
            lines: Vec::new(),
            valid: 0,
            stalled: None,
            frame: None,
            dirty: None,
            buf: String::new(),
            styles: Vec::new(),
            out: Vec::new(),
            states: HashMap::new(),
            interned: 0,
            prune_at: PRUNE_MIN,
            worker: None,
            alone: false,
        }
    }

    pub fn language(&self) -> &'static Language {
        self.lang
    }

    /// The syntax set has loaded (does not block). False forever for plain text and huge files.
    pub fn ready(&mut self) -> bool {
        if self.engine.is_some() {
            return true;
        }
        if !self.enabled || !self.warmed.load(Ordering::Acquire) {
            return false;
        }
        let Some(shared) = SHARED.get() else {
            return false;
        };
        let syntax: Option<&'static SyntaxReference> = self
            .lang
            .syntax
            .and_then(|name| shared.set.find_syntax_by_name(name));
        let Some(syntax) = syntax else {
            self.enabled = false;
            return false;
        };
        let engine = Engine::new(shared, syntax);
        self.intern(engine.initial.clone());
        self.engine = Some(engine);
        true
    }

    /// Blocks until the syntax set has loaded. Returns `ready()`.
    pub fn wait_ready(&mut self) -> bool {
        if let (true, Some(name)) = (self.enabled, self.lang.syntax) {
            warm(name);
            self.warmed.store(true, Ordering::Release);
        }
        self.ready()
    }

    /// Lines [line, line + old) were replaced by `new` lines. A change inside one line is `edited(l, 1, 1)`.
    pub fn edited(&mut self, line: usize, old: usize, new: usize) {
        // An edit below the coloured part changes nothing there: catching
        // up from `valid` is as far off as before, so `spans` keeps waiting.
        if line < self.valid {
            self.stalled = None;
        }
        // The job under way stays good if it parses only lines above the edit.
        if self.worker.as_ref().is_some_and(|w| line < w.end) {
            self.cancel();
        }
        let len = self.lines.len();
        if line >= len {
            return;
        }
        // The first edited line keeps what is known of it, and its colours
        // until it is parsed again: they are still right for what is left
        // of its start.
        let kept = (old >= 1 && new >= 1).then(|| {
            let e = &mut self.lines[line];
            (e.slow, e.defer, e.spans.take())
        });
        let (mut old, mut new) = (old, new);
        if new == 0 {
            // The line after the removed ones takes their place: treat it as changed too.
            old += 1;
            new = 1;
        }
        let old = old.min(len - line);
        // The edited line starts where it did; the lines after it are unknown.
        let start = self.lines[line].start.clone();
        self.lines
            .splice(line..line + old, (0..new).map(|_| Entry::default()));
        self.lines[line].start = start;
        if let Some((slow, defer, spans)) = kept {
            let e = &mut self.lines[line];
            (e.slow, e.defer, e.spans) = (slow, defer, spans);
        }
        self.valid = self.valid.min(line);
        if let Some(d) = self.dirty.take() {
            let map = |x: usize, inside: usize| {
                if x < line {
                    x
                } else if x >= line + old {
                    x - old + new
                } else {
                    inside
                }
            };
            let r = map(d.start, line)..map(d.end, line + new);
            self.dirty = (r.start < r.end).then_some(r);
        }
    }

    /// The view starts drawing a frame: from here to `end_frame`, the calls
    /// to `spans` share one `CATCH_UP` of time.
    pub fn begin_frame(&mut self) {
        self.frame = Some(None);
    }

    pub fn end_frame(&mut self) {
        self.frame = None;
    }

    /// Spans for `line` of `rope`. When `line` is too far from the
    /// highlighted part of the file to parse now, the spans it had before
    /// (stale, or None) and `work` catches up. None when not ready or not
    /// highlighting.
    pub fn spans(&mut self, rope: &Rope, line: usize) -> Option<&[Span]> {
        if !self.ready() {
            return None;
        }
        self.sync_len(rope);
        if line >= self.lines.len() {
            return None;
        }
        if line >= self.valid {
            if let Some(at) = self.stalled {
                self.stalled = Some(at.min(line));
                return self.unpack(line);
            }
            let deadline = match self.frame {
                Some(Some(d)) => d,
                frame => {
                    let d = Instant::now() + CATCH_UP;
                    if frame.is_some() {
                        self.frame = Some(Some(d));
                    }
                    d
                }
            };
            while self.valid <= line {
                let e = &self.lines[self.valid];
                // In a frame a long line is left to the parsing thread: one
                // that has colours keeps them meanwhile.
                let long = rope.line(self.valid).len_bytes() > PROBE && (e.spans.is_none() || !self.alone);
                let defer = self.frame.is_some() && (e.defer || long);
                if defer || Instant::now() >= deadline {
                    self.stalled = Some(line);
                    return self.unpack(line);
                }
                self.step(rope, Some(line));
            }
        }
        self.unpack(line)
    }

    /// Advances the cache towards the end of the file, waiting at most
    /// `budget` for it (zero: takes what is parsed and returns). True while
    /// there is more to do (also while the syntax set is still loading).
    pub fn work(&mut self, rope: &Rope, budget: Duration) -> bool {
        if !self.ready() {
            return self.enabled;
        }
        self.sync_len(rope);
        let t = Instant::now();
        if self.worker.is_none() && !self.alone && self.valid < self.lines.len() {
            let engine = self.engine.as_ref().expect("ready");
            self.worker = Worker::spawn(engine.shared, engine.syntax);
            self.alone = self.worker.is_none();
        }
        if self.alone {
            while self.valid < self.lines.len() {
                self.step(rope, None);
                if t.elapsed() >= budget {
                    break;
                }
            }
        } else {
            loop {
                while let Some(d) = self.worker.as_ref().and_then(|w| w.done.try_recv().ok()) {
                    self.take(d);
                }
                if self.valid >= self.lines.len() {
                    break;
                }
                if !self.worker.as_ref().is_some_and(|w| w.busy) {
                    self.dispatch(rope);
                }
                let left = budget.saturating_sub(t.elapsed());
                if left.is_zero() {
                    break;
                }
                let Some(w) = &self.worker else { break };
                match w.done.recv_timeout(left) {
                    Ok(d) => self.take(d),
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => {
                        // The thread is gone: parse here from now on.
                        self.worker = None;
                        self.alone = true;
                        return self.work(rope, budget.saturating_sub(t.elapsed()));
                    }
                }
            }
        }
        if self.stalled.is_some_and(|at| self.valid + NEAR >= at) {
            self.stalled = None;
        }
        self.valid < self.lines.len()
    }

    /// The parsing thread is on a job: `work` will have more to take in
    /// soon, but not at once.
    pub fn waiting(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.busy)
    }

    /// Lines whose colours changed since they were last handed out by `spans`, if any.
    /// Repaint the visible ones. Lines the caller edited are the caller's to repaint.
    pub fn take_dirty(&mut self) -> Option<Range<usize>> {
        let d = self.dirty.take()?;
        let r = d.start..d.end.min(self.lines.len());
        (r.start < r.end).then_some(r)
    }

    /// Number of lines known to be highlighted correctly from the top.
    pub fn highlighted_lines(&self) -> usize {
        self.valid
    }

    /// Bytes the cache holds, about: the lines, their spans and the
    /// distinct start states.
    pub fn cache_bytes(&self) -> usize {
        let lines = self.lines.capacity() * std::mem::size_of::<Entry>();
        let spans: usize = self
            .lines
            .iter()
            .filter_map(|e| e.spans.as_ref())
            .map(|s| s.len() * std::mem::size_of::<Packed>())
            .sum();
        let states: usize = self.states.values().flatten().map(|s| state_bytes(s)).sum();
        lines + spans + states
    }

    /// The spans of `line`, unpacked into `out`.
    fn unpack(&mut self, line: usize) -> Option<&[Span]> {
        let packed = self.lines[line].spans.as_deref()?;
        let styles = &self.styles;
        self.out.clear();
        self.out.extend(packed.iter().map(|p| Span {
            start: p.start as usize,
            end: p.end as usize,
            style: styles[p.style as usize],
        }));
        Some(&self.out)
    }

    fn pack(&mut self, spans: &[Span]) -> Box<[Packed]> {
        spans
            .iter()
            .map(|s| {
                let style = match self.styles.iter().position(|x| *x == s.style) {
                    Some(i) => i,
                    None => {
                        self.styles.push(s.style);
                        self.styles.len() - 1
                    }
                };
                Packed { start: s.start as u16, end: s.end as u16, style: style as u16 }
            })
            .collect()
    }

    /// The one kept state equal to `s`.
    fn intern(&mut self, s: Arc<State>) -> Arc<State> {
        let mut h = DefaultHasher::new();
        s.1.path.as_slice().hash(&mut h);
        let bucket = self.states.entry(h.finish()).or_default();
        if let Some(found) = bucket.iter().find(|x| Arc::ptr_eq(x, &s) || ***x == *s) {
            return found.clone();
        }
        bucket.push(s.clone());
        self.interned += 1;
        if self.interned >= self.prune_at {
            // Drop the states no line starts with any more.
            self.states.retain(|_, b| {
                b.retain(|x| Arc::strong_count(x) > 1);
                !b.is_empty()
            });
            self.interned = self.states.values().map(Vec::len).sum();
            self.prune_at = (self.interned * 2).max(PRUNE_MIN);
        }
        s
    }

    fn mark_dirty(&mut self, line: usize) {
        self.dirty = Some(match self.dirty.take() {
            Some(d) => d.start.min(line)..d.end.max(line + 1),
            None => line..line + 1,
        });
    }

    /// Makes the cache as long as the rope. Normally only grows it from empty.
    fn sync_len(&mut self, rope: &Rope) {
        let n = rope.len_lines();
        let len = self.lines.len();
        if n == len {
            return;
        }
        self.cancel();
        if n < len {
            self.lines.truncate(n);
            self.valid = self.valid.min(n);
            return;
        }
        self.lines.resize_with(n, Entry::default);
        if len == 0 {
            self.lines[0].start = self.engine.as_ref().map(|e| e.initial.clone());
            self.valid = 0;
        } else if self.valid >= len {
            // The last line's end state is needed for the new ones.
            self.valid = len - 1;
            self.lines[len - 1].ok = false;
        }
    }

    /// Sends the parsing thread the lines from `valid` on.
    fn dispatch(&mut self, rope: &Rope) {
        let from = self.valid;
        let n = (self.lines.len() - from).min(JOB_LINES);
        let slow = self.lines[from..from + n].iter().map(|e| e.slow).collect();
        let start = self.lines[from].start.clone().expect("start state of the first unknown line");
        let Some(w) = &mut self.worker else { return };
        let job = Job { round: w.current(), rope: rope.clone(), from, start, slow };
        if w.jobs.send(job).is_ok() {
            w.busy = true;
            w.end = from + n;
        } else {
            self.worker = None;
            self.alone = true;
        }
    }

    /// Takes in what the parsing thread sent, as far as it follows on from
    /// `valid`; drops the job once it no longer does.
    fn take(&mut self, d: Done) {
        let Some(w) = &mut self.worker else { return };
        if d.round != w.current() || !w.busy {
            return;
        }
        if d.last {
            w.busy = false;
        }
        let mut line = d.from;
        for (start, p) in d.parsed {
            if line < self.valid {
                line += 1;
                continue;
            }
            let follows = line == self.valid
                && line < self.lines.len()
                && self.lines[line].start.as_ref().is_some_and(|s| Arc::ptr_eq(s, &start) || **s == *start);
            if !follows {
                self.cancel();
                return;
            }
            self.finish(p, None);
            line += 1;
            if self.valid != line {
                // Converged, or at the end: the rest is known already.
                self.cancel();
                return;
            }
        }
    }

    fn cancel(&mut self) {
        if let Some(w) = &mut self.worker {
            w.cancel();
        }
    }

    /// Highlights line `valid` here and moves `valid` on.
    fn step(&mut self, rope: &Rope, asked: Option<usize>) {
        let i = self.valid;
        let start = self.lines[i]
            .start
            .clone()
            .expect("start state of the first unknown line");
        let engine = self.engine.as_ref().expect("ready");
        let p = parse(engine, &mut self.buf, &start, rope.line(i), self.lines[i].slow);
        self.finish(p, asked);
    }

    /// Stores what parsing line `valid` gave and moves `valid` on, jumping
    /// over lines that converge.
    fn finish(&mut self, p: Parsed, asked: Option<usize>) {
        let i = self.valid;
        let packed = self.pack(&p.spans);
        let end = self.intern(p.end);
        let entry = &mut self.lines[i];
        let changed = entry.spans.as_deref() != Some(&packed[..]);
        entry.spans = Some(packed);
        entry.ok = true;
        entry.slow = p.slow;
        entry.defer = p.defer;
        if changed && asked != Some(i) {
            self.mark_dirty(i);
        }

        self.valid = i + 1;
        let len = self.lines.len();
        if self.valid >= len {
            return;
        }
        let next = &mut self.lines[self.valid];
        let same = next
            .start
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, &end) || **s == *end);
        if next.ok && same {
            // Converged: every `ok` line from here on is still right.
            let mut h = self.valid;
            while h < len && self.lines[h].ok {
                h += 1;
            }
            if h < len && self.lines[h].start.is_none() {
                // No start state there; redo the line before it to get one.
                h -= 1;
                self.lines[h].ok = false;
            }
            self.valid = h;
        } else {
            next.start = Some(if same {
                next.start.take().expect("same")
            } else {
                end
            });
            next.ok = false;
        }
    }
}

/// Interned states are pruned once there are this many, and then each time
/// their number doubles.
const PRUNE_MIN: usize = 4096;

/// Bytes of a parse state, about: per level of scope, the scope, its
/// context on the parse stack, its style and style cache.
fn state_bytes(s: &State) -> usize {
    std::mem::size_of::<State>() + s.1.path.as_slice().len() * 192
}

/// Parses `line` from `start`; `slow` is the line's count of slow parses.
fn parse(engine: &Engine, buf: &mut String, start: &Arc<State>, line: RopeSlice, slow: u8) -> Parsed {
    let plain = |slow| Parsed { spans: Vec::new(), end: start.clone(), slow, defer: false };
    if slow >= SLOW || line.len_bytes() > MAX_LINE_BYTES + 2 {
        return plain(slow);
    }
    buf.clear();
    for chunk in line.chunks() {
        buf.push_str(chunk);
    }
    if buf.ends_with('\n') {
        buf.pop();
        if buf.ends_with('\r') {
            buf.pop();
        }
    }
    let text_len = buf.len();
    buf.push('\n');
    let buf: &str = buf;
    // Timed twice when slow, the first time maybe compiling.
    let probe_slow = || too_slow(engine, start, buf, text_len) && too_slow(engine, start, buf, text_len);
    if text_len > MAX_LINE_BYTES {
        plain(0)
    } else if text_len > PROBE && probe_slow() {
        plain(SLOW)
    } else {
        let t = cpu_time();
        let (spans, end) = highlight_line(engine, start, buf, text_len);
        let took = cpu_time().saturating_sub(t);
        let slow = if text_len > PROBE && took > SLOW_LINE { slow + 1 } else { 0 };
        Parsed { spans, end, slow, defer: took > DEFER_LINE }
    }
}

/// Spans of each line of `text`, parsed from the top; blocks while the syntax set
/// loads. None when the language has no syntax or `text` is too large to highlight.
/// Lines longer than `MAX_LINE_BYTES` get no spans.
pub fn highlight_text(lang: &'static Language, text: &str) -> Option<Vec<Vec<Span>>> {
    let name = lang.syntax?;
    if text.len() > MAX_FILE_BYTES {
        return None;
    }
    let shared: &'static Shared = SHARED.get_or_init(load);
    let syntax = shared.set.find_syntax_by_name(name)?;
    let engine = Engine::new(shared, syntax);
    let mut state = engine.initial.clone();
    let mut buf = String::new();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.len() > MAX_LINE_BYTES {
            out.push(Vec::new());
            continue;
        }
        buf.clear();
        buf.push_str(line);
        buf.push('\n');
        let (spans, end) = highlight_line(&engine, &state, &buf, line.len());
        out.push(spans);
        state = end;
    }
    Some(out)
}

/// Whether parsing `line` (of `text_len` bytes and its "\n") would take
/// longer than `PROBE_LIMIT`, judged by the time its first `PROBE` bytes take.
fn too_slow(engine: &Engine, start: &Arc<State>, line: &str, text_len: usize) -> bool {
    let mut cut = PROBE;
    while !line.is_char_boundary(cut) {
        cut -= 1;
    }
    let mut parse = start.0.clone();
    let t = cpu_time();
    let _ = parse.parse_line(&line[..cut], engine.set());
    cpu_time().saturating_sub(t).as_secs_f64() * (text_len as f64 / cut as f64) > PROBE_LIMIT.as_secs_f64()
}

/// CPU time of this thread: what a parse costs, whatever else the machine
/// is doing.
fn cpu_time() -> Duration {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `ts` is a valid timespec to write to.
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } != 0 {
        return Duration::ZERO;
    }
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}

/// Spans of one line (with its "\n") and the state after it.
fn highlight_line(
    engine: &Engine,
    start: &Arc<State>,
    line: &str,
    text_len: usize,
) -> (Vec<Span>, Arc<State>) {
    let (mut parse, mut hstate) = (**start).clone();
    let Ok(ops) = parse.parse_line(line, engine.set()) else {
        return (Vec::new(), start.clone());
    };
    let mut spans: Vec<Span> = Vec::new();
    for (style, _, range) in RangedHighlightIterator::new(&mut hstate, &ops, line, &engine.hl) {
        let end = range.end.min(text_len);
        if range.start >= end {
            continue;
        }
        let style = to_style(style);
        if style == Style::default() {
            continue;
        }
        match spans.last_mut() {
            Some(last) if last.end == range.start && last.style == style => last.end = end,
            _ => spans.push(Span {
                start: range.start,
                end,
                style,
            }),
        }
    }
    let end = if start.0 == parse && start.1 == hstate {
        start.clone()
    } else {
        Arc::new((parse, hstate))
    };
    (spans, end)
}

fn to_style(s: syntect::highlighting::Style) -> Style {
    let c = s.foreground;
    let fg = (c != DEFAULT_FG).then_some([c.r, c.g, c.b]);
    Style {
        fg,
        bold: s.font_style.contains(FontStyle::BOLD),
        italic: s.font_style.contains(FontStyle::ITALIC),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::{self, LANGUAGES, PLAIN};
    use std::collections::HashMap;
    use std::path::Path;

    /// xorshift64*.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
    }

    fn lang_of(file: &str) -> &'static Language {
        lang::detect(Path::new(file), "")
    }

    fn ready(lang: &'static Language, bytes: usize) -> Highlighter {
        let mut h = Highlighter::new(lang, bytes);
        assert!(h.wait_ready());
        h
    }

    fn all_spans(lang: &'static Language, rope: &Rope) -> Vec<Vec<Span>> {
        let mut h = ready(lang, rope.len_bytes());
        // The whole file first: `spans` alone gives up on a line that takes
        // longer than `CATCH_UP`, which a busy machine can make any line do.
        while h.work(rope, Duration::from_millis(10)) {}
        (0..rope.len_lines())
            .map(|i| h.spans(rope, i).expect("in reach").to_vec())
            .collect()
    }

    fn style_at(spans: &[Span], text: &str, needle: &str) -> Style {
        let at = text
            .find(needle)
            .unwrap_or_else(|| panic!("{needle} not in {text}"));
        spans
            .iter()
            .find(|s| s.start <= at && at + needle.len() <= s.end)
            .map(|s| s.style)
            .unwrap_or_default()
    }

    fn fg(c: u32) -> Option<[u8; 3]> {
        Some([(c >> 16) as u8, (c >> 8) as u8, c as u8])
    }

    #[test]
    fn every_syntax_exists() {
        let set = two_face::syntax::extra_newlines();
        for l in LANGUAGES {
            let name = l.syntax.expect("table rows have a syntax");
            assert!(
                set.find_syntax_by_name(name).is_some(),
                "{}: no syntax named {name:?}",
                l.name
            );
        }
        // And each one opens.
        for l in LANGUAGES {
            assert!(Highlighter::new(l, 10).wait_ready(), "{}", l.name);
        }
    }

    #[test]
    fn theme_has_no_backgrounds() {
        let t = theme();
        assert!(t.settings.background.is_none());
        assert!(t.scopes.iter().all(|s| s.style.background.is_none()));
    }

    #[test]
    fn palette() {
        let text = "fn main() { let x = \"s\"; // c }\n";
        let rope = Rope::from_str(text);
        let spans = all_spans(lang_of("a.rs"), &rope);
        let line = text.trim_end();
        let s = &spans[0];
        assert_eq!(
            style_at(s, line, "fn"),
            Style {
                fg: fg(VIOLET),
                ..Style::default()
            }
        );
        assert_eq!(
            style_at(s, line, "let"),
            Style {
                fg: fg(VIOLET),
                ..Style::default()
            }
        );
        assert_eq!(
            style_at(s, line, "main"),
            Style {
                fg: fg(BLUE),
                ..Style::default()
            }
        );
        assert_eq!(
            style_at(s, line, "\"s\""),
            Style {
                fg: fg(MINT),
                ..Style::default()
            }
        );
        assert_eq!(
            style_at(s, line, "// c }"),
            Style {
                fg: fg(MUTED),
                bold: false,
                italic: true
            }
        );
        assert_eq!(style_at(s, line, "x"), Style::default());
        // Spans are sorted, disjoint, inside the line.
        for w in s.windows(2) {
            assert!(w[0].end <= w[1].start);
        }
        assert!(s.iter().all(|sp| sp.start < sp.end && sp.end <= line.len()));
    }

    #[test]
    fn palette_other_languages() {
        let check = |file: &str, text: &str, needle: &str, want: Style| {
            let rope = Rope::from_str(text);
            let spans = all_spans(lang_of(file), &rope);
            let line = text.lines().next().unwrap();
            assert_eq!(style_at(&spans[0], line, needle), want, "{file}: {needle}");
        };
        let c = |c: u32| Style {
            fg: fg(c),
            ..Style::default()
        };
        check("a.py", "def f(x): return 1.5 # c\n", "def", c(VIOLET));
        check("a.py", "def f(x): return 1.5 # c\n", "1.5", c(ORANGE));
        check(
            "a.ts",
            "class C extends D { m(): number { return null } }\n",
            "C",
            c(YELLOW),
        );
        check(
            "a.ts",
            "class C extends D { m(): number { return null } }\n",
            "number",
            c(YELLOW),
        );
        check("a.go", "func F(x int) error { return nil }\n", "F", c(BLUE));
        check(
            "a.md",
            "# Title\n",
            "Title",
            Style {
                fg: fg(BLUE),
                bold: true,
                italic: false,
            },
        );
        check(
            "a.md",
            "Some **bold** and `code`\n",
            "bold",
            Style {
                fg: None,
                bold: true,
                italic: false,
            },
        );
        check("a.md", "Some **bold** and `code`\n", "code", c(MINT));
        check("a.md", "- item\n", "-", c(VIOLET));
        check("a.md", "see [x](http://y)\n", "http://y", c(BLUE));
        check("a.html", "<a href=\"z\">t</a>\n", "a", c(VIOLET));
        check("a.html", "<a href=\"z\">t</a>\n", "href", c(YELLOW));
        check("a.html", "<a href=\"z\">t</a>\n", "\"z\"", c(MINT));
        check("a.diff", "+new\n", "new", c(MINT));
        check("a.diff", "-old\n", "old", c(CORAL));
        check("a.diff", "@@ -1 +1 @@\n", "@@", c(VIOLET));
        check("a.json", "{\"k\": true}\n", "true", c(ORANGE));
        check("a.css", "a { color: red; }\n", "color", c(BLUE));
        check(
            "a.sql",
            "SELECT 1 -- c\n",
            "-- c",
            Style {
                fg: fg(MUTED),
                bold: false,
                italic: true,
            },
        );
    }

    #[test]
    fn plain_and_huge_files_never_highlight() {
        let mut h = Highlighter::new(&PLAIN, 10);
        assert!(!h.wait_ready());
        let rope = Rope::from_str("x\n");
        assert!(h.spans(&rope, 0).is_none());
        assert!(!h.work(&rope, Duration::from_millis(1)));

        let mut h = Highlighter::new(lang_of("a.rs"), MAX_FILE_BYTES + 1);
        assert!(!h.wait_ready());
        assert!(h.spans(&Rope::from_str("fn x() {}\n"), 0).is_none());
    }

    #[test]
    fn long_line_is_unstyled_and_keeps_state() {
        let long = format!("let s = \"{}\";", "a".repeat(MAX_LINE_BYTES));
        // The long line opens a block comment; it must not leak into the next line.
        let text = format!("fn a() {{}}\n{long} /*\nfn b() {{}}\n");
        let rope = Rope::from_str(&text);
        let spans = all_spans(lang_of("a.rs"), &rope);
        assert!(spans[1].is_empty());
        assert_eq!(
            style_at(&spans[2], "fn b() {}", "fn"),
            Style {
                fg: fg(VIOLET),
                ..Style::default()
            }
        );
    }

    #[test]
    fn catch_up_limit_then_work() {
        // Far more than `CATCH_UP` lets `spans` parse.
        let src = rust_source(20_000);
        let rope = Rope::from_str(&src);
        let mut h = ready(lang_of("a.rs"), rope.len_bytes());
        let far = rope.len_lines() - 5;
        while h.highlighted_lines() < 10 {
            h.work(&rope, Duration::from_millis(1));
        }
        assert!(h.spans(&rope, far).is_none());
        // Given up: no more tries until `work` comes near.
        let t = Instant::now();
        assert!(h.spans(&rope, far + 1).is_none());
        assert!(t.elapsed() < CATCH_UP);
        // Lines already coloured still come.
        assert!(h.spans(&rope, 3).is_some());
        while h.work(&rope, Duration::from_millis(5)) {}
        let dirty = h.take_dirty().expect("work coloured lines");
        assert!(dirty.contains(&far));
        assert!(h.spans(&rope, far).is_some());
        let fresh = all_spans(lang_of("a.rs"), &rope);
        assert_eq!(h.spans(&rope, far).unwrap(), &fresh[far][..]);
    }

    #[test]
    fn crlf_and_last_line() {
        let rope = Rope::from_str("let a = 1;\r\nlet b = 2;");
        let spans = all_spans(lang_of("a.rs"), &rope);
        assert!(spans[0].iter().all(|s| s.end <= "let a = 1;".len()));
        assert!(!spans[1].is_empty());
    }

    fn rust_source(lines: usize) -> String {
        let chunk = [
            "/// Docs for the thing.",
            "#[derive(Debug, Clone)]",
            "pub struct Thing<'a> {",
            "    name: &'a str, // the name",
            "    count: u32,",
            "}",
            "",
            "impl<'a> Thing<'a> {",
            "    pub fn new(name: &'a str) -> Self {",
            "        let s = \"a \\\"quoted\\\" string\";",
            "        /* block",
            "           comment */",
            "        let r = r#\"raw \"string\"\"#;",
            "        Thing { name, count: 0x1f + 3 }",
            "    }",
            "}",
        ];
        let mut out = String::new();
        let mut i = 0;
        while i < lines {
            out.push_str(chunk[i % chunk.len()]);
            out.push('\n');
            i += 1;
        }
        out
    }

    fn python_source() -> String {
        let chunk = [
            "import os",
            "",
            "@decorator",
            "class Thing(Base):",
            "    \"\"\"Docstring",
            "    spanning lines.\"\"\"",
            "    def run(self, x: int) -> str:",
            "        s = f\"value {x!r}\"  # comment",
            "        t = '''triple",
            "        single'''",
            "        return s + r\"\\d+\"",
        ];
        chunk
            .iter()
            .cycle()
            .take(220)
            .map(|l| format!("{l}\n"))
            .collect()
    }

    fn markdown_source() -> String {
        let chunk = [
            "# Heading",
            "",
            "Some **bold** and *italic* text with `code` and a [link](http://x).",
            "",
            "- item one",
            "- item two",
            "",
            "```rust",
            "fn main() { let x = \"s\"; }",
            "```",
            "",
            "> a quote",
            "<!-- comment -->",
        ];
        chunk
            .iter()
            .cycle()
            .take(220)
            .map(|l| format!("{l}\n"))
            .collect()
    }

    /// Random edits through a rope; the cache and what the caller painted stay right.
    fn fuzz(file: &str, text: String, seed: u64) {
        let lang = lang_of(file);
        let tokens = [
            "/*", "*/", "\"", "\"\"\"", "'''", "\n", "x", " ", "{", "}", "//", "#", "`", "```",
            "'", "<!--", "-->", "fn ", "*", "\n\n",
        ];
        let mut rng = Rng(seed);
        let mut rope = Rope::from_str(&text);
        let mut h = ready(lang, rope.len_bytes());
        // What the caller has on screen, by line.
        let mut painted: HashMap<usize, Vec<Span>> = HashMap::new();

        fn refresh(h: &mut Highlighter, rope: &Rope, painted: &mut HashMap<usize, Vec<Span>>) {
            while let Some(d) = h.take_dirty() {
                for l in d {
                    if let Some(p) = painted.get_mut(&l)
                        && let Some(s) = h.spans(rope, l)
                    {
                        *p = s.to_vec();
                    }
                }
            }
        }

        fn shift(painted: &mut HashMap<usize, Vec<Span>>, line: usize, old: usize, new: usize) {
            *painted = painted
                .drain()
                .filter(|(l, _)| *l < line || *l >= line + old)
                .map(|(l, s)| {
                    if l >= line + old {
                        (l + new - old, s)
                    } else {
                        (l, s)
                    }
                })
                .collect();
        }

        for _ in 0..200 {
            let chars = rope.len_chars();
            match rng.below(10) {
                0..=4 => {
                    let at = rng.below(chars + 1);
                    let t = tokens[rng.below(tokens.len())];
                    let line = rope.char_to_line(at);
                    rope.insert(at, t);
                    let n = t.matches('\n').count();
                    h.edited(line, 1, 1 + n);
                    shift(&mut painted, line, 1, 1 + n);
                }
                5..=7 if chars > 0 => {
                    let a = rng.below(chars);
                    let b = (a + 1 + rng.below(4)).min(chars);
                    let (la, lb) = (rope.char_to_line(a), rope.char_to_line(b));
                    rope.remove(a..b);
                    h.edited(la, lb - la + 1, 1);
                    shift(&mut painted, la, lb - la + 1, 1);
                }
                8 if rope.len_lines() > 2 => {
                    // Remove a whole line, reported as replaced by nothing.
                    let l = rng.below(rope.len_lines() - 1);
                    let (a, b) = (rope.line_to_char(l), rope.line_to_char(l + 1));
                    rope.remove(a..b);
                    h.edited(l, 1, 0);
                    shift(&mut painted, l, 1, 0);
                }
                _ => {
                    // Insert a whole line before another, reported as a pure insertion.
                    let l = rng.below(rope.len_lines());
                    let t = ["/* open", "*/", "\"\"\"", "x = 1", "```"][rng.below(5)];
                    rope.insert(rope.line_to_char(l), &format!("{t}\n"));
                    h.edited(l, 0, 1);
                    shift(&mut painted, l, 0, 1);
                }
            }
            let n = rope.len_lines();
            let top = rng.below(n);
            let frame = rng.below(2) == 0;
            if frame {
                h.begin_frame();
            }
            for l in top..(top + 30).min(n) {
                match h.spans(&rope, l) {
                    Some(s) => {
                        painted.insert(l, s.to_vec());
                    }
                    None => {
                        painted.remove(&l);
                    }
                }
            }
            if frame {
                h.end_frame();
            }
            if rng.below(3) == 0 {
                h.work(&rope, Duration::from_micros(rng.below(300) as u64));
            }
            refresh(&mut h, &rope, &mut painted);
        }
        while h.work(&rope, Duration::from_millis(10)) {}
        refresh(&mut h, &rope, &mut painted);

        let fresh = all_spans(lang, &rope);
        assert_eq!(h.highlighted_lines(), rope.len_lines());
        for (i, want) in fresh.iter().enumerate() {
            assert_eq!(
                h.spans(&rope, i).unwrap(),
                &want[..],
                "{file} seed {seed}: line {i}: {:?}",
                rope.line(i)
            );
        }
        for (l, s) in &painted {
            assert_eq!(
                s, &fresh[*l],
                "{file} seed {seed}: painted line {l} is stale"
            );
        }
    }

    #[test]
    fn incremental_equals_full_rust() {
        for seed in 1..=4 {
            fuzz("a.rs", rust_source(300), seed * 7919);
        }
    }

    #[test]
    fn incremental_equals_full_python() {
        for seed in 1..=4 {
            fuzz("a.py", python_source(), seed * 104_729);
        }
    }

    #[test]
    fn incremental_equals_full_markdown() {
        for seed in 1..=4 {
            fuzz("a.md", markdown_source(), seed * 1_299_709);
        }
    }

    #[test]
    fn block_comment_recolours_below_and_converges() {
        let src = rust_source(400);
        let mut rope = Rope::from_str(&src);
        let mut h = ready(lang_of("a.rs"), rope.len_bytes());
        for l in 0..60 {
            h.spans(&rope, l);
        }
        while h.work(&rope, Duration::from_millis(10)) {}
        h.take_dirty();
        // Open a comment on line 20: everything below changes.
        let at = rope.line_to_char(20);
        rope.insert(at, "/*");
        h.edited(20, 1, 1);
        for l in 20..60 {
            h.spans(&rope, l);
        }
        while h.work(&rope, Duration::from_millis(10)) {}
        let d = h.take_dirty().expect("lines below changed");
        assert!(d.start <= 60 && d.end >= 390, "{d:?}");
        // Close it again on the next line: converges back quickly.
        let at = rope.line_to_char(21);
        rope.insert(at, "*/");
        h.edited(21, 1, 1);
        h.spans(&rope, 21);
        assert!(h.highlighted_lines() > 21);
        while h.work(&rope, Duration::from_millis(10)) {}
        let fresh = all_spans(lang_of("a.rs"), &rope);
        for (i, want) in fresh.iter().enumerate() {
            assert_eq!(h.spans(&rope, i).unwrap(), &want[..], "line {i}");
        }
    }

    #[test]
    fn whole_text() {
        let rust = lang_of("a.rs");
        let text = "fn main() {\r\n    let s = \"/*\";\n}\n";
        let lines = highlight_text(rust, text).unwrap();
        assert_eq!(lines.len(), 3);
        // The same spans the incremental highlighter gives.
        let rope = Rope::from_str(&text.replace("\r\n", "\n"));
        let want = all_spans(rust, &rope);
        assert_eq!(&lines[..], &want[..3]);
        let kw = &lines[0][0];
        assert_eq!((kw.start, kw.end), (0, 2));
        assert!(kw.style.fg.is_some());
        // The string does not open a comment for the next line.
        assert!(lines[2].iter().all(|s| s.end <= 1));
        // Long lines get no spans; the next line still does.
        let long = format!("let x = \"{}\";\nfn f() {{}}", "a".repeat(MAX_LINE_BYTES));
        let lines = highlight_text(rust, &long).unwrap();
        assert!(lines[0].is_empty());
        assert!(!lines[1].is_empty());
        assert_eq!(highlight_text(rust, "").unwrap().len(), 0);
        assert!(highlight_text(&PLAIN, "fn main() {}").is_none());
        let big = "a".repeat(MAX_FILE_BYTES + 1);
        assert!(highlight_text(rust, &big).is_none());
    }

    #[test]
    fn typing_converges_at_once() {
        let src = rust_source(10_000);
        let mut rope = Rope::from_str(&src);
        let mut h = ready(lang_of("a.rs"), rope.len_bytes());
        while h.work(&rope, Duration::from_millis(50)) {}
        h.take_dirty();
        let at = rope.line_to_char(5003) + 8;
        rope.insert(at, "y");
        h.edited(5003, 1, 1);
        h.spans(&rope, 5003);
        // One line parsed, then the state matched the cached one.
        assert_eq!(h.highlighted_lines(), rope.len_lines());
        assert_eq!(h.take_dirty(), None);
    }

    /// What a fresh highlighter gives for every line of `rope`.
    fn fresh(file: &str, rope: &Rope) -> Vec<Vec<Span>> {
        all_spans(lang_of(file), rope)
    }

    fn finish_work(h: &mut Highlighter, rope: &Rope) {
        while h.work(rope, Duration::from_millis(20)) {}
    }

    fn assert_fresh(h: &mut Highlighter, file: &str, rope: &Rope) {
        let want = fresh(file, rope);
        assert_eq!(h.highlighted_lines(), rope.len_lines());
        for (i, w) in want.iter().enumerate() {
            assert_eq!(h.spans(rope, i).unwrap(), &w[..], "line {i}: {:?}", rope.line(i));
        }
    }

    #[test]
    fn cache_is_small_per_line() {
        let src = rust_source(20_000);
        let rope = Rope::from_str(&src);
        let mut h = ready(lang_of("a.rs"), rope.len_bytes());
        finish_work(&mut h, &rope);
        let per_line = h.cache_bytes() / rope.len_lines();
        // About 1.6 KB a line when every line kept its own state and spans as `Span`s.
        assert!(per_line < 200, "{per_line} bytes a line");
        // Lines that start alike share one state.
        let distinct: usize = h.states.values().map(Vec::len).sum();
        assert!(distinct < 100, "{distinct} states");
    }

    #[test]
    fn work_does_not_wait_for_a_slow_line() {
        // A long word costs the Rust grammar tens of milliseconds a parse.
        let mut text = rust_source(50);
        text.push_str(&format!("let {} = 1;\n", "abcdefghij".repeat(150)));
        text.push_str(&rust_source(50));
        let rope = Rope::from_str(&text);
        let mut h = ready(lang_of("a.rs"), rope.len_bytes());
        let mut worst = Duration::ZERO;
        loop {
            let t = Instant::now();
            let more = h.work(&rope, Duration::ZERO);
            worst = worst.max(t.elapsed());
            if !more {
                break;
            }
            if h.waiting() {
                std::thread::sleep(Duration::from_micros(200));
            }
        }
        let bound = if cfg!(debug_assertions) { 20 } else { 2 };
        assert!(worst < Duration::from_millis(bound), "work took {worst:?}");
        assert_fresh(&mut h, "a.rs", &rope);
    }

    #[test]
    fn edits_while_the_thread_parses_keep_colours_right() {
        let src = rust_source(6000);
        let mut rope = Rope::from_str(&src);
        let mut h = ready(lang_of("a.rs"), rope.len_bytes());
        let mut rng = Rng(77);
        for round in 0..60 {
            // A job under way, then an edit above it, inside it or below it.
            h.work(&rope, Duration::from_micros(300));
            let n = rope.len_lines();
            let line = match round % 3 {
                0 => rng.below(h.highlighted_lines().max(1)),
                1 => (h.highlighted_lines() + rng.below(200)).min(n - 1),
                _ => (h.highlighted_lines() + JOB_LINES + rng.below(500)).min(n - 1),
            };
            match rng.below(4) {
                0 => {
                    // Delete a run of lines across what the thread works on.
                    let k = (1 + rng.below(300)).min(n - 1 - line);
                    let (a, b) = (rope.line_to_char(line), rope.line_to_char(line + k));
                    rope.remove(a..b);
                    h.edited(line, k, 0);
                }
                1 => {
                    let at = rope.line_to_char(line);
                    rope.insert(at, "/* open\n");
                    h.edited(line, 1, 2);
                }
                2 => {
                    let at = rope.line_to_char(line);
                    rope.insert(at, "*/");
                    h.edited(line, 1, 1);
                }
                _ => {
                    let at = rope.line_to_char(line);
                    rope.insert(at, "\"");
                    h.edited(line, 1, 1);
                }
            }
            if rng.below(2) == 0 {
                h.begin_frame();
                for l in line.saturating_sub(5)..(line + 30).min(rope.len_lines()) {
                    h.spans(&rope, l);
                }
                h.end_frame();
            }
        }
        finish_work(&mut h, &rope);
        assert_fresh(&mut h, "a.rs", &rope);
    }

    #[test]
    fn enter_keeps_the_colours_of_a_long_line() {
        let long = format!("    let s = \"{}\"; // note", "a b ".repeat(100));
        let text = format!("fn f() {{\n{long}\n}}\n");
        let mut rope = Rope::from_str(&text);
        let mut h = ready(lang_of("a.rs"), rope.len_bytes());
        finish_work(&mut h, &rope);
        let before = h.spans(&rope, 1).unwrap().to_vec();
        assert!(!before.is_empty());
        // Enter at the end of the line.
        let at = rope.line_to_char(1) + long.chars().count();
        rope.insert(at, "\n");
        h.edited(1, 1, 2);
        h.begin_frame();
        // Left to the thread; meanwhile the line shows what it had.
        assert_eq!(h.spans(&rope, 1).unwrap(), &before[..]);
        h.end_frame();
        finish_work(&mut h, &rope);
        assert_fresh(&mut h, "a.rs", &rope);
    }

    #[test]
    fn packed_spans_round_trip() {
        let text = markdown_source() + &python_source();
        let rope = Rope::from_str(&text);
        let mut h = ready(lang_of("a.md"), rope.len_bytes());
        finish_work(&mut h, &rope);
        assert_fresh(&mut h, "a.md", &rope);
        let whole = highlight_text(lang_of("a.md"), &text).unwrap();
        for (i, w) in whole.iter().enumerate() {
            assert_eq!(h.spans(&rope, i).unwrap(), &w[..], "line {i}");
        }
    }
}
