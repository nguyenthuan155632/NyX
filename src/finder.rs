//! The file finder (⌘P): the files under a directory, listed on background
//! threads, and a fuzzy match of the query against their paths.
//!
//! Listing honours .gitignore, .ignore and the global git excludes (the
//! `ignore` crate, ripgrep's walker), skips `.git` and does not follow
//! symlinks. Matching is a subsequence match scored the way fzf does:
//! bonuses at the start of a path segment, after `_ - .`, at camelCase
//! humps and for runs of consecutive characters, a small one for each
//! character in the file name, and penalties for gaps. Case is ignored,
//! so `DatacheckScript` finds `datacheck_script.rb`; an uppercase letter
//! of the query that meets the same letter counts a little more.

use std::cmp::Ordering;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as Atomic};
use std::sync::{Arc, Mutex, OnceLock};

use ignore::{WalkBuilder, WalkState};

/// Most files listed; the scan stops there.
pub const MAX_FILES: usize = 500_000;
/// Best matches kept in order; the list scrolls through these.
pub const LIMIT: usize = 300;

/// Paths relative to the root, packed into one string.
#[derive(Clone, Default)]
pub struct Index {
    text: String,
    /// End of each path in `text`; each starts where the one before ends.
    ends: Vec<u32>,
    /// Where the file name starts, from the start of the path.
    names: Vec<u32>,
}

impl Index {
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    pub fn path(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        &self.text[start..self.ends[i] as usize]
    }

    /// Byte offset of the file name in `path(i)`.
    pub fn name_start(&self, i: usize) -> usize {
        self.names[i] as usize
    }

    pub fn push(&mut self, path: &str) {
        let name = path.rfind('/').map_or(0, |i| i + 1);
        self.text.push_str(path);
        self.ends.push(self.text.len() as u32);
        self.names.push(name as u32);
    }
}

/// What the scan threads share with the finder.
#[derive(Default)]
struct Shared {
    found: Mutex<Vec<String>>,
    count: AtomicUsize,
    cancel: AtomicBool,
    done: AtomicBool,
    capped: AtomicBool,
    /// A wake-up was sent and `take` has not run since.
    woken: AtomicBool,
}

/// A running scan of a directory. Dropping it stops the scan.
pub struct Scan {
    shared: Arc<Shared>,
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.shared.cancel.store(true, Atomic::Relaxed);
    }
}

/// One scan thread's paths, handed over in batches.
struct Batch {
    paths: Vec<String>,
    shared: Arc<Shared>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Batch {
    fn flush(&mut self) {
        if self.paths.is_empty() {
            return;
        }
        self.shared.found.lock().unwrap().append(&mut self.paths);
        if !self.shared.woken.swap(true, Atomic::AcqRel) {
            (self.wake)();
        }
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        self.flush();
    }
}

impl Scan {
    /// Lists the files under `root` on background threads. `wake` is
    /// called when found paths are waiting for `take`, and once more when
    /// the scan is done.
    pub fn start(root: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Scan {
        let shared = Arc::new(Shared::default());
        let scan = Scan { shared: shared.clone() };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let spawned = std::thread::Builder::new().name("nyx-finder".into()).spawn({
            let wake = wake.clone();
            let shared = shared.clone();
            move || {
                walk(&root, &shared, &wake);
                shared.done.store(true, Atomic::Release);
                shared.woken.store(true, Atomic::Release);
                wake();
            }
        });
        if spawned.is_err() {
            shared.done.store(true, Atomic::Release);
        }
        scan
    }

    /// Moves the paths found since the last call into `index`; true when
    /// there were any.
    pub fn take(&self, index: &mut Index) -> bool {
        self.shared.woken.store(false, Atomic::Release);
        let found = std::mem::take(&mut *self.shared.found.lock().unwrap());
        for path in &found {
            index.push(path);
        }
        !found.is_empty()
    }

    /// The scan has ended; paths it found may still wait for `take`.
    pub fn done(&self) -> bool {
        self.shared.done.load(Atomic::Acquire)
    }

    /// It stopped at `MAX_FILES`.
    pub fn capped(&self) -> bool {
        self.shared.capped.load(Atomic::Acquire)
    }
}

fn walk(root: &Path, shared: &Arc<Shared>, wake: &Arc<dyn Fn() + Send + Sync>) {
    // Scanning the home directory would go through ~/Library: hundreds of
    // thousands of files nobody opens in an editor, behind privacy prompts.
    let home = dirs::home_dir().is_some_and(|h| h == root);
    let walker = WalkBuilder::new(root)
        .hidden(false)
        .parents(true)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        // .gitignore applies outside git repositories too.
        .require_git(false)
        .follow_links(false)
        .filter_entry(move |e| {
            let name = e.file_name();
            name != ".git" && !(home && e.depth() == 1 && name == "Library")
        })
        .build_parallel();
    walker.run(|| {
        let mut batch = Batch { paths: Vec::new(), shared: shared.clone(), wake: wake.clone() };
        Box::new(move |entry| {
            if batch.shared.cancel.load(Atomic::Relaxed) {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else {
                return WalkState::Continue;
            };
            let Some(kind) = entry.file_type() else {
                return WalkState::Continue;
            };
            // A symlink is listed unless it leads to a directory.
            if kind.is_dir() || (kind.is_symlink() && std::fs::metadata(entry.path()).is_ok_and(|m| m.is_dir())) {
                return WalkState::Continue;
            }
            // Paths that are not UTF-8 could not be opened by name again.
            let Some(rel) = entry.path().strip_prefix(root).ok().and_then(Path::to_str) else {
                return WalkState::Continue;
            };
            if rel.is_empty() {
                return WalkState::Continue;
            }
            batch.paths.push(rel.to_owned());
            let n = batch.shared.count.fetch_add(1, Atomic::Relaxed) + 1;
            // Small batches at first, so the list fills at once.
            let size = if n < 2048 { 32 } else { 1024 };
            if batch.paths.len() >= size {
                batch.flush();
            }
            if n >= MAX_FILES {
                batch.shared.capped.store(true, Atomic::Release);
                batch.shared.cancel.store(true, Atomic::Relaxed);
                return WalkState::Quit;
            }
            WalkState::Continue
        })
    });
}

// Scores, as in fzf.
const SCORE_MATCH: i32 = 16;
const GAP_START: i32 = -3;
const GAP_EXT: i32 = -1;
/// At the start of the path or after `/`.
const BONUS_SLASH: i32 = 9;
/// After `_`, `-`, `.`, a space and other punctuation.
const BONUS_BOUNDARY: i32 = 8;
/// An uppercase letter after a lowercase one, a digit after a non-digit.
const BONUS_CAMEL: i32 = 7;
/// Inside a run of matched characters.
const BONUS_CONSECUTIVE: i32 = -(GAP_START + GAP_EXT);
/// The bonus of the first query character counts this many times.
const FIRST_MULTIPLIER: i32 = 2;
/// For each character matched in the file name rather than a directory.
const BONUS_NAME: i32 = 3;
/// For an uppercase letter of the query on the same uppercase letter.
const BONUS_CASE: i32 = 1;
const NONE: i32 = i32::MIN / 2;

/// A query, ready to match.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    /// Without spaces, in lowercase.
    bytes: Vec<u8>,
    /// The same as typed: an uppercase letter prefers its own case.
    typed: Vec<u8>,
    /// The query has a `/`: no preference for the file name.
    path: bool,
}

impl Query {
    pub fn new(text: &str) -> Query {
        let typed: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let bytes = typed.iter().map(u8::to_ascii_lowercase).collect();
        Query { bytes, typed, path: text.contains('/') }
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    fn eq(&self, q: u8, p: u8) -> bool {
        q == p.to_ascii_lowercase()
    }

    /// Extra for query character `i` on `p` when it was typed in uppercase
    /// and `p` is that very letter.
    fn cased(&self, i: usize, p: u8) -> i32 {
        if p.is_ascii_uppercase() && self.typed[i] == p { BONUS_CASE } else { 0 }
    }

    /// Smallest window `first..=last` of `path` that can hold the match,
    /// or `None` when the query is not a subsequence of it.
    fn window(&self, path: &[u8]) -> Option<(usize, usize)> {
        let q = &self.bytes;
        let mut i = 0;
        let mut first = 0;
        for (j, &p) in path.iter().enumerate() {
            if self.eq(q[i], p) {
                if i == 0 {
                    first = j;
                }
                i += 1;
                if i == q.len() {
                    break;
                }
            }
        }
        if i < q.len() {
            return None;
        }
        // The last query character as far right as the rest allows.
        let mut i = q.len();
        let mut last = path.len();
        for j in (first..path.len()).rev() {
            if self.eq(q[i - 1], path[j]) {
                if i == q.len() {
                    last = j;
                }
                i -= 1;
                if i == 0 {
                    break;
                }
            }
        }
        Some((first, last))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Slash,
    Delimiter,
    Lower,
    Upper,
    Digit,
    Other,
}

fn class(b: u8) -> Class {
    match b {
        b'/' => Class::Slash,
        b'a'..=b'z' => Class::Lower,
        b'A'..=b'Z' => Class::Upper,
        b'0'..=b'9' => Class::Digit,
        b'_' | b'-' | b'.' | b' ' | b',' | b':' | b';' | b'|' | b'+' | b'@' | b'(' | b')' | b'[' | b']' => Class::Delimiter,
        _ => Class::Other,
    }
}

/// Bonus for matching a character of class `cur` after one of `prev`.
fn bonus(prev: Class, cur: Class) -> i32 {
    match (prev, cur) {
        (_, Class::Slash | Class::Delimiter) => BONUS_BOUNDARY,
        (Class::Slash, _) => BONUS_SLASH,
        (Class::Delimiter, _) => BONUS_BOUNDARY,
        (Class::Lower, Class::Upper) => BONUS_CAMEL,
        (Class::Lower | Class::Upper | Class::Other, Class::Digit) => BONUS_CAMEL,
        _ => 0,
    }
}

/// Buffers reused from one path to the next.
#[derive(Default)]
pub struct Scratch {
    bonus: Vec<i32>,
    score: Vec<i32>,
    chunk: Vec<i32>,
    /// Where each match came from, when positions are wanted.
    from: Vec<u32>,
}

/// Score of `query` against `path`, whose file name starts at `name`;
/// `None` when it does not match. Higher is better.
pub fn score(query: &Query, path: &str, name: usize, scratch: &mut Scratch) -> Option<i32> {
    run::<false>(query, path.as_bytes(), name, scratch).map(|(s, _)| s)
}

/// The byte offsets of `path` that the best match uses, for highlighting.
pub fn positions(query: &Query, path: &str, name: usize) -> Vec<usize> {
    let mut scratch = Scratch::default();
    run::<true>(query, path.as_bytes(), name, &mut scratch).map_or_else(Vec::new, |(_, p)| p)
}

/// The match as a table of query characters by path bytes inside the
/// window that can hold it: `score[i][j]` is the best score with query
/// character `i` at byte `j`.
fn run<const TRACE: bool>(query: &Query, path: &[u8], name: usize, s: &mut Scratch) -> Option<(i32, Vec<usize>)> {
    let q = &query.bytes;
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let (first, last) = query.window(path)?;
    let w = last + 1 - first;
    let win = &path[first..=last];
    s.bonus.clear();
    let mut prev = if first == 0 { Class::Slash } else { class(path[first - 1]) };
    for (j, &b) in win.iter().enumerate() {
        let cur = class(b);
        let name_bonus = if !query.path && first + j >= name { BONUS_NAME } else { 0 };
        s.bonus.push(bonus(prev, cur) + name_bonus);
        prev = cur;
    }
    let rows = if TRACE { q.len() } else { 2 };
    s.score.clear();
    s.score.resize(rows * w, NONE);
    s.chunk.clear();
    s.chunk.resize(rows * w, 0);
    if TRACE {
        s.from.clear();
        s.from.resize(q.len() * w, u32::MAX);
    }
    // First row.
    for (j, &b) in win.iter().enumerate() {
        if query.eq(q[0], b) {
            s.score[j] = SCORE_MATCH + s.bonus[j] * FIRST_MULTIPLIER + query.cased(0, b);
            s.chunk[j] = s.bonus[j];
        }
    }
    for (i, &qc) in q.iter().enumerate().skip(1) {
        let (pr, cr) = if TRACE { ((i - 1) * w, i * w) } else { (((i - 1) % 2) * w, (i % 2) * w) };
        // Best score of the row above at some k <= j - 2, less the gap.
        let mut gap = NONE;
        let mut gap_from = u32::MAX;
        for (j, &b) in win.iter().enumerate() {
            if j >= 2 {
                let open = s.score[pr + j - 2] + GAP_START;
                if open >= gap + GAP_EXT {
                    gap = open;
                    gap_from = (j - 2) as u32;
                } else {
                    gap += GAP_EXT;
                }
            }
            s.score[cr + j] = NONE;
            if j == 0 || !query.eq(qc, b) {
                continue;
            }
            let hit = SCORE_MATCH + query.cased(i, b);
            let b = s.bonus[j];
            let diag = s.score[pr + j - 1];
            let chunk = s.chunk[pr + j - 1];
            let run = if diag > NONE { diag + hit + b.max(chunk).max(BONUS_CONSECUTIVE) } else { NONE };
            let skip = if gap > NONE { gap + hit + b } else { NONE };
            if run == NONE && skip == NONE {
                continue;
            }
            if run >= skip {
                s.score[cr + j] = run;
                s.chunk[cr + j] = if b >= BONUS_BOUNDARY { b } else { chunk };
                if TRACE {
                    s.from[cr + j] = (j - 1) as u32;
                }
            } else {
                s.score[cr + j] = skip;
                s.chunk[cr + j] = b;
                if TRACE {
                    s.from[cr + j] = gap_from;
                }
            }
        }
    }
    let lr = if TRACE { (q.len() - 1) * w } else { ((q.len() - 1) % 2) * w };
    let (mut best, mut at) = (NONE, 0);
    for j in 0..w {
        if s.score[lr + j] > best {
            best = s.score[lr + j];
            at = j;
        }
    }
    if best == NONE {
        return None;
    }
    let mut pos = Vec::new();
    if TRACE {
        pos.resize(q.len(), 0);
        let mut j = at;
        for i in (0..q.len()).rev() {
            pos[i] = first + j;
            if i > 0 {
                j = s.from[i * w + j] as usize;
            }
        }
    }
    Some((best, pos))
}

/// A matching path: its score and its index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub score: i32,
    pub index: u32,
}

/// Best first; between equal scores, the shorter path, then by name.
fn order(index: &Index, a: &Hit, b: &Hit) -> Ordering {
    b.score.cmp(&a.score).then_with(|| {
        let (pa, pb) = (index.path(a.index as usize), index.path(b.index as usize));
        pa.len().cmp(&pb.len()).then_with(|| pa.cmp(pb))
    })
}

/// Threads for matching.
fn threads() -> usize {
    static N: OnceLock<usize> = OnceLock::new();
    *N.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()).min(16))
}

/// Below this many paths one thread matches faster than several.
const PARALLEL_FROM: usize = 16_384;

/// Matches `query` against the paths `ids` gives, on several threads when
/// there are many.
fn match_each(query: &Query, index: &Index, n: usize, ids: impl Fn(usize) -> u32 + Sync) -> Vec<Hit> {
    let one = |range: Range<usize>| {
        let mut scratch = Scratch::default();
        let mut out = Vec::new();
        for k in range {
            let id = ids(k);
            let i = id as usize;
            if let Some(score) = score(query, index.path(i), index.name_start(i), &mut scratch) {
                out.push(Hit { score, index: id });
            }
        }
        out
    };
    let t = threads();
    if n < PARALLEL_FROM || t == 1 {
        return one(0..n);
    }
    let chunk = n.div_ceil(t);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..t)
            .map(|k| {
                let range = (k * chunk).min(n)..((k + 1) * chunk).min(n);
                let one = &one;
                scope.spawn(move || one(range))
            })
            .collect();
        let mut all = Vec::new();
        for h in handles {
            all.extend(h.join().unwrap_or_default());
        }
        all
    })
}

/// Matches `query` against the paths in `range`.
pub fn match_range(query: &Query, index: &Index, range: Range<usize>) -> Vec<Hit> {
    if query.is_empty() {
        return range.map(|i| Hit { score: 0, index: i as u32 }).collect();
    }
    let start = range.start;
    match_each(query, index, range.len(), |k| (start + k) as u32)
}

/// Matches `query` again against paths that matched before.
pub fn rematch(query: &Query, index: &Index, hits: &[Hit]) -> Vec<Hit> {
    match_each(query, index, hits.len(), |k| hits[k].index)
}

/// The best `limit` of `hits`, in order. Reorders `hits`.
pub fn best(index: &Index, hits: &mut [Hit], limit: usize) -> Vec<Hit> {
    let cmp = |a: &Hit, b: &Hit| order(index, a, b);
    if hits.len() > limit && limit > 0 {
        hits.select_nth_unstable_by(limit - 1, cmp);
    }
    let mut top = hits[..hits.len().min(limit)].to_vec();
    top.sort_unstable_by(cmp);
    top
}

/// First visible row so that `selected` is inside a window of `rows` rows.
pub fn scroll_to(selected: usize, scroll: usize, rows: usize) -> usize {
    if selected < scroll {
        selected
    } else if selected >= scroll + rows {
        selected + 1 - rows
    } else {
        scroll
    }
}

/// The finder open in a window.
pub struct Finder {
    pub root: PathBuf,
    pub query: String,
    /// IME composition, matched as if typed after the query.
    pub preedit: String,
    index: Arc<Index>,
    /// Lists the files: into `index`, or into `fresh` when `index` came
    /// from a cache and the scan brings it up to date.
    scan: Option<Scan>,
    fresh: Option<Index>,
    capped: bool,
    /// Every match of `matched_for` among the first `matched_upto` paths.
    matches: Vec<Hit>,
    matched_for: Option<String>,
    matched_upto: usize,
    /// The best matches, in order.
    pub top: Vec<Hit>,
    pub selected: usize,
    pub scroll: usize,
    /// Trackpad scrolling not yet worth a whole row, in pixels.
    pub scroll_px: f64,
    /// Changes whenever what the list shows changes, apart from the
    /// selection and the scroll position.
    pub rev: u64,
}

impl Finder {
    /// Opens on `root`, showing `cached` (a listing of it from before) at
    /// once while a new scan brings it up to date.
    pub fn new(root: PathBuf, cached: Option<Arc<Index>>, wake: impl Fn() + Send + Sync + 'static) -> Finder {
        let scan = Scan::start(root.clone(), wake);
        let fresh = cached.is_some().then(Index::default);
        let mut f = Finder {
            root,
            query: String::new(),
            preedit: String::new(),
            index: cached.unwrap_or_default(),
            scan: Some(scan),
            fresh,
            capped: false,
            matches: Vec::new(),
            matched_for: None,
            matched_upto: 0,
            top: Vec::new(),
            selected: 0,
            scroll: 0,
            scroll_px: 0.0,
            rev: 0,
        };
        f.refilter();
        f
    }

    pub fn index(&self) -> &Index {
        &self.index
    }

    /// Paths listed so far.
    pub fn total(&self) -> usize {
        self.index.len()
    }

    /// Paths that match.
    pub fn matched(&self) -> usize {
        self.matches.len()
    }

    pub fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    pub fn capped(&self) -> bool {
        self.capped
    }

    /// The text matched: the query and the composition.
    pub fn text(&self) -> String {
        format!("{}{}", self.query, self.preedit)
    }

    /// Takes what the scan found since the last call. Returns the listing
    /// when the scan has just finished, for the next open to start from.
    pub fn poll(&mut self) -> Option<Arc<Index>> {
        let scan = self.scan.as_ref()?;
        let done = scan.done();
        let grew = match self.fresh.as_mut() {
            Some(fresh) => {
                scan.take(fresh);
                false
            }
            None => scan.take(Arc::make_mut(&mut self.index)),
        };
        let capped = scan.capped();
        if grew {
            self.refilter();
        }
        if !done {
            return None;
        }
        self.capped = capped;
        self.scan = None;
        if let Some(fresh) = self.fresh.take() {
            self.index = Arc::new(fresh);
            self.matched_for = None;
            self.refilter();
        }
        self.rev += 1;
        Some(self.index.clone())
    }

    /// Matches the text again where it or the listing changed.
    pub fn refilter(&mut self) {
        let text = self.text();
        let query = Query::new(&text);
        let len = self.index.len();
        let same = self.matched_for.as_deref().map(Query::new) == Some(query.clone());
        if same && self.matched_upto == len {
            return;
        }
        let index = &*self.index;
        let mut added = match_range(&query, index, self.matched_upto.min(len)..len);
        if same {
            // Only new paths: merge their best with the best so far.
            self.matches.extend_from_slice(&added);
            added.extend_from_slice(&self.top);
            self.top = best(index, &mut added, LIMIT);
            self.selected = self.selected.min(self.top.len().saturating_sub(1));
        } else {
            let narrower = self
                .matched_for
                .as_deref()
                .is_some_and(|old| !old.trim().is_empty() && text.starts_with(old));
            self.matches = if narrower {
                let mut kept = rematch(&query, index, &self.matches);
                kept.append(&mut added);
                kept
            } else {
                match_range(&query, index, 0..len)
            };
            self.top = best(index, &mut self.matches, LIMIT);
            self.selected = 0;
            self.scroll = 0;
        }
        self.matched_for = Some(text);
        self.matched_upto = len;
        self.rev += 1;
    }

    pub fn push(&mut self, text: &str) {
        self.query.extend(text.chars().filter(|c| !c.is_control()));
        self.refilter();
    }

    pub fn pop(&mut self) {
        self.query.pop();
        self.refilter();
    }

    /// Move the selection; `rows` is how many rows the list shows.
    pub fn step(&mut self, delta: isize, rows: usize) {
        let n = self.top.len() as isize;
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        self.reveal(rows);
    }

    /// Scroll so the selection is in view, without empty rows at the end.
    pub fn reveal(&mut self, rows: usize) {
        let max = self.top.len().saturating_sub(rows);
        self.scroll = scroll_to(self.selected, self.scroll, rows).min(max);
    }

    /// Scroll the list by whole rows (positive: towards the end); the
    /// selection stays where it is.
    pub fn scroll_by(&mut self, rows_delta: i32, rows: usize) {
        let max = self.top.len().saturating_sub(rows) as i64;
        self.scroll = (self.scroll as i64 + rows_delta as i64).clamp(0, max) as usize;
    }

    /// Path of result `row`, relative to the root.
    pub fn path(&self, row: usize) -> Option<&str> {
        self.top.get(row).map(|h| self.index.path(h.index as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn index(paths: &[&str]) -> Index {
        let mut index = Index::default();
        for p in paths {
            index.push(p);
        }
        index
    }

    fn ranked(paths: &[&str], query: &str) -> Vec<String> {
        let index = index(paths);
        let q = Query::new(query);
        let mut hits = match_range(&q, &index, 0..index.len());
        best(&index, &mut hits, LIMIT).iter().map(|h| index.path(h.index as usize).to_string()).collect()
    }

    fn sc(query: &str, path: &str) -> Option<i32> {
        let name = path.rfind('/').map_or(0, |i| i + 1);
        score(&Query::new(query), path, name, &mut Scratch::default())
    }

    #[test]
    fn index_packs_paths() {
        let i = index(&["a.rs", "src/main.rs", "x/y/z"]);
        assert_eq!(i.len(), 3);
        assert_eq!(i.path(0), "a.rs");
        assert_eq!(i.path(1), "src/main.rs");
        assert_eq!(&i.path(1)[i.name_start(1)..], "main.rs");
        assert_eq!(&i.path(2)[i.name_start(2)..], "z");
    }

    #[test]
    fn file_name_beats_directory() {
        let r = ranked(&["src/domain/x.rs", "src/main.rs", "main/lib.rs"], "main");
        assert_eq!(r[0], "src/main.rs");
        assert_eq!(r.len(), 3);
        assert!(sc("main", "src/main.rs") > sc("main", "src/domain/x.rs"));
    }

    #[test]
    fn subsequence_across_directories() {
        assert!(sc("sm", "src/main.rs").is_some());
        assert_eq!(ranked(&["src/main.rs", "docs/guide.txt"], "sm"), ["src/main.rs"]);
        assert!(sc("xyz", "src/main.rs").is_none());
        assert!(sc("mainx", "src/main.rs").is_none());
    }

    #[test]
    fn boundaries_and_runs_score_higher() {
        // Start of a segment beats the middle of a word.
        assert!(sc("r", "src/render.rs") > sc("r", "src/xr.rs"));
        // camelCase humps.
        assert!(sc("fb", "src/FooBar.rs") > sc("fb", "src/foobar.rs"));
        // After `_`, `-` and `.`.
        assert!(sc("b", "a_b") > sc("b", "ab"));
        assert!(sc("b", "a-b") > sc("b", "ab"));
        // A run beats a scattered match.
        assert!(sc("abc", "xabcx") > sc("abc", "xaxbxcx"));
        let r = ranked(&["crates/nyx-vt/src/term.rs", "src/terminal.rs"], "terminal");
        assert_eq!(r[0], "src/terminal.rs");
    }

    #[test]
    fn case_is_ignored_but_preferred() {
        assert!(sc("readme", "README.md").is_some());
        assert!(sc("README", "README.md").is_some());
        assert!(sc("Readme", "README.md").is_some());
        // A class name finds the file named after it in snake case.
        assert!(sc("DatacheckScript", "app/models/datacheck_script.rb").is_some());
        let r = ranked(&["app/models/datacheck.rb", "app/models/datacheck_script.rb"], "DatacheckScript");
        assert_eq!(r, ["app/models/datacheck_script.rb"]);
        // The same letters in the typed case come first.
        assert_eq!(ranked(&["makefile", "Makefile"], "Make"), ["Makefile", "makefile"]);
        assert_eq!(ranked(&["Makefile", "makefile"], "make"), ["Makefile", "makefile"]);
    }

    #[test]
    fn slash_matches_the_path() {
        assert!(sc("src/m", "src/main.rs").is_some());
        assert!(sc("src/m", "srcmain.rs").is_none());
        // With a slash the name gets no extra weight.
        let r = ranked(&["docs/src.md", "src/docs.md"], "src/");
        assert_eq!(r, ["src/docs.md"]);
        let r = ranked(&["a/main/b.rs", "main.rs"], "main/");
        assert_eq!(r, ["a/main/b.rs"]);
    }

    #[test]
    fn spaces_are_ignored() {
        assert_eq!(sc("ma in", "main.rs"), sc("main", "main.rs"));
    }

    #[test]
    fn positions_are_the_scored_ones() {
        let q = Query::new("main");
        assert_eq!(positions(&q, "src/main.rs", 4), vec![4, 5, 6, 7]);
        let q = Query::new("sm");
        assert_eq!(positions(&q, "src/main.rs", 4), vec![0, 4]);
        // The trace finds the same best as the score.
        for (query, path) in [("ab", "a/xab/ab"), ("rs", "src/render.rs"), ("fb", "x/FooBar/foo_bar")] {
            let q = Query::new(query);
            let name = path.rfind('/').map_or(0, |i| i + 1);
            let pos = positions(&q, path, name);
            assert_eq!(pos.len(), q.bytes.len(), "{query} {path}");
            assert!(pos.windows(2).all(|w| w[0] < w[1]));
            for (k, &p) in pos.iter().enumerate() {
                assert!(q.eq(q.bytes[k], path.as_bytes()[p]));
            }
        }
        assert!(positions(&Query::new("zz"), "src/main.rs", 4).is_empty());
    }

    #[test]
    fn empty_query_lists_shortest_first() {
        let r = ranked(&["b/long/path.rs", "z.rs", "a.rs", "c/d.rs"], "");
        assert_eq!(r, ["a.rs", "z.rs", "c/d.rs", "b/long/path.rs"]);
    }

    #[test]
    fn best_keeps_the_limit_in_order() {
        let paths: Vec<String> = (0..1000).map(|i| format!("dir{}/file{i}.rs", i % 7)).collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let index = index(&refs);
        let q = Query::new("file1");
        let mut hits = match_range(&q, &index, 0..index.len());
        let mut all = hits.clone();
        all.sort_by(|a, b| order(&index, a, b));
        let top = best(&index, &mut hits, 20);
        assert_eq!(top, all[..20]);
    }

    #[test]
    fn parallel_match_finds_the_same() {
        let paths: Vec<String> = (0..PARALLEL_FROM * 2 + 7).map(|i| format!("d{}/f{i}.txt", i % 13)).collect();
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        let index = index(&refs);
        let q = Query::new("d3f1");
        let mut par = match_range(&q, &index, 0..index.len());
        let mut one = Vec::new();
        let mut scratch = Scratch::default();
        for i in 0..index.len() {
            if let Some(score) = score(&q, index.path(i), index.name_start(i), &mut scratch) {
                one.push(Hit { score, index: i as u32 });
            }
        }
        par.sort_by_key(|h| h.index);
        assert_eq!(par, one);
    }

    #[test]
    fn scroll_keeps_selection_visible() {
        assert_eq!(scroll_to(0, 0, 6), 0);
        assert_eq!(scroll_to(5, 0, 6), 0);
        assert_eq!(scroll_to(6, 0, 6), 1);
        assert_eq!(scroll_to(9, 1, 6), 4);
        assert_eq!(scroll_to(2, 4, 6), 2);
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-finder-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn scan_all(root: &Path) -> Vec<String> {
        let scan = Scan::start(root.to_path_buf(), || {});
        let deadline = Instant::now() + Duration::from_secs(10);
        while !scan.done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut index = Index::default();
        scan.take(&mut index);
        let mut paths: Vec<String> = (0..index.len()).map(|i| index.path(i).to_string()).collect();
        paths.sort();
        paths
    }

    #[test]
    fn scan_honours_gitignore() {
        let dir = temp_dir("ignore");
        let write = |p: &str| {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        };
        write(".gitignore");
        std::fs::write(dir.join(".gitignore"), "target/\n*.log\n").unwrap();
        for p in ["src/main.rs", "README.md", ".env.example", "target/debug/nyx", "build.log", ".git/config", "docs/a b.md"] {
            write(p);
        }
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        std::os::unix::fs::symlink(dir.join("src"), dir.join("loop")).unwrap();
        std::os::unix::fs::symlink(dir.join("README.md"), dir.join("readme-link")).unwrap();
        let paths = scan_all(&dir);
        assert_eq!(paths, [".env.example", ".gitignore", "README.md", "docs/a b.md", "readme-link", "src/main.rs"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finder_streams_and_narrows() {
        let dir = temp_dir("finder");
        for p in ["src/main.rs", "src/finder.rs", "src/find.rs", "README.md"] {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let mut f = Finder::new(dir.clone(), None, || {});
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut listing = None;
        while listing.is_none() && Instant::now() < deadline {
            listing = f.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        let listing = listing.expect("scan finished");
        assert_eq!(f.total(), 4);
        assert_eq!(f.matched(), 4);
        assert!(!f.scanning());
        f.push("fi");
        assert_eq!(f.matched(), 2);
        f.push("nd");
        assert_eq!(f.path(0), Some("src/find.rs"));
        f.preedit = "e".into();
        f.refilter();
        assert_eq!(f.path(0), Some("src/finder.rs"));
        assert_eq!(f.matched(), 1);
        f.preedit.clear();
        f.pop();
        f.pop();
        assert_eq!(f.matched(), 2);
        // Opened again with the listing: everything at once, then refreshed.
        let mut g = Finder::new(dir.clone(), Some(listing), || {});
        assert_eq!(g.total(), 4);
        std::fs::write(dir.join("new.txt"), "x").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while g.scanning() && Instant::now() < deadline {
            g.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(g.total(), 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Match times on a made-up tree of 200,000 paths. Run with
    /// `cargo test --release finder_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn finder_speed() {
        let dirs = ["src", "crates/nyx-vt/src", "crates/nyx-pty/src", "docs", "tests/fixtures", "vendor/winit/src/platform_impl/macos", "node_modules/@scope/package/lib", "assets/icons/dark"];
        let words = ["main", "render", "terminal", "finder", "config", "session", "parser", "window", "input", "status", "scene", "event"];
        let exts = ["rs", "md", "toml", "json", "ts", "png"];
        let mut index = Index::default();
        let mut k = 0usize;
        while index.len() < 200_000 {
            let d = dirs[k % dirs.len()];
            let w1 = words[(k / 7) % words.len()];
            let w2 = words[(k / 3) % words.len()];
            let e = exts[k % exts.len()];
            index.push(&format!("{d}/{w1}_{}/{w2}{k}.{e}", k % 97));
            k += 1;
        }
        for query in ["", "m", "main", "src/main", "rndr", "termcfg", "zzz", "ParserWindow"] {
            let q = Query::new(query);
            let start = Instant::now();
            let mut hits = match_range(&q, &index, 0..index.len());
            let matched = start.elapsed();
            let top = best(&index, &mut hits, LIMIT);
            let total = start.elapsed();
            let start = Instant::now();
            let mut scratch = Scratch::default();
            let one = (0..index.len()).filter(|&i| score(&q, index.path(i), index.name_start(i), &mut scratch).is_some()).count();
            let single = start.elapsed();
            assert_eq!(one, hits.len());
            println!(
                "{query:>14}: {:>7} matches, match {:>6.2} ms, with top {} {:>6.2} ms, one thread {:>6.2} ms",
                hits.len(),
                matched.as_secs_f64() * 1000.0,
                top.len(),
                total.as_secs_f64() * 1000.0,
                single.as_secs_f64() * 1000.0
            );
        }
    }
}
