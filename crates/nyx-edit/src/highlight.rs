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

mod palette;
mod parse;
mod worker;

use palette::*;
pub use palette::theme;
use parse::{Engine, Parsed, SHARED, Shared, State, parse, warm};
pub use parse::{highlight_text, preload};
use worker::{Done, JOB_LINES, Job, Worker};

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

#[cfg(test)]
mod tests;
