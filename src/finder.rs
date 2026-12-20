//! The file finder (⌘P): the files under a directory, listed on background
//! threads, and a fuzzy match of the query against their paths. In text
//! mode (⌘⇧F) it searches the files' contents instead (see `search`).
//!
//! Listing honours .gitignore, .ignore and the global git excludes (the
//! `ignore` crate, ripgrep's walker), skips `.git` and does not follow
//! symlinks. Only regular files are listed, and symlinks to them. Matching is a subsequence match scored the way fzf does:
//! bonuses at the start of a path segment, after `_ - .`, at camelCase
//! humps and for runs of consecutive characters, a small one for each
//! character in the file name, and penalties for gaps. Case is ignored,
//! so `DatacheckScript` finds `datacheck_script.rb`; an uppercase letter
//! of the query that meets the same letter counts a little more.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as Atomic};
use std::sync::{Arc, Mutex, OnceLock};

use ignore::{WalkBuilder, WalkState};

use crate::search;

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
    /// Recent files put first, before the walk began.
    seeds: Mutex<Vec<String>>,
    /// Those of them the walk came to.
    walked: Mutex<Vec<String>>,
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
    /// Lists the files under `root` on background threads. Those of
    /// `recent` the walk would list come first, before the walk begins,
    /// and are not listed again. `wake` is called when found paths are
    /// waiting for `take`, and once more when the scan is done.
    pub fn start(root: PathBuf, recent: Vec<String>, wake: impl Fn() + Send + Sync + 'static) -> Scan {
        let shared = Arc::new(Shared::default());
        let scan = Scan { shared: shared.clone() };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let spawned = std::thread::Builder::new().name("nyx-finder".into()).spawn({
            let wake = wake.clone();
            let shared = shared.clone();
            move || {
                let seeds = if recent.is_empty() { Vec::new() } else { listed_among(&root, &recent, &shared.cancel) };
                if !seeds.is_empty() {
                    shared.count.store(seeds.len(), Atomic::Relaxed);
                    shared.found.lock().unwrap().extend(seeds.iter().cloned());
                    *shared.seeds.lock().unwrap() = seeds.clone();
                    if !shared.woken.swap(true, Atomic::AcqRel) {
                        wake();
                    }
                }
                let skip: HashSet<String> = seeds.into_iter().collect();
                walk(&root, &shared, &wake, &skip);
                shared.done.store(true, Atomic::Release);
                shared.woken.store(true, Atomic::Release);
                wake();
            }
        });
        if spawned.is_err() {
            // Nothing will be listed: say so, or the finder waits forever.
            shared.done.store(true, Atomic::Release);
            shared.woken.store(true, Atomic::Release);
            wake();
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

    /// Recent files put first that the walk did not come to: gone or
    /// ignored since, unless the walk stopped at `MAX_FILES`.
    fn unwalked(&self) -> HashSet<String> {
        let walked = self.shared.walked.lock().unwrap();
        self.shared.seeds.lock().unwrap().iter().filter(|p| !walked.contains(p)).cloned().collect()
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

/// The walk the finder and the search in files make of `root`.
pub fn walker(root: &Path) -> WalkBuilder {
    walker_keeping(root, |_| true)
}

/// The same walk, going only into the entries `keep` takes.
fn walker_keeping(root: &Path, keep: impl Fn(&ignore::DirEntry) -> bool + Send + Sync + 'static) -> WalkBuilder {
    // Scanning the home directory would go through ~/Library: hundreds of
    // thousands of files nobody opens in an editor, behind privacy prompts.
    let home = dirs::home_dir().is_some_and(|h| h == root);
    let mut b = WalkBuilder::new(root);
    b.hidden(false)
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
            name != ".git" && !(home && e.depth() == 1 && name == "Library") && keep(e)
        });
    b
}

/// What the walk lists: regular files, and symlinks that lead to one; not
/// FIFOs, sockets or devices, which could block whoever opens them. Its
/// path relative to `root`, which must be UTF-8 to be opened by name
/// again.
fn listable<'a>(entry: &'a ignore::DirEntry, root: &Path) -> Option<&'a str> {
    let kind = entry.file_type()?;
    if !kind.is_file() && !(kind.is_symlink() && std::fs::metadata(entry.path()).is_ok_and(|m| m.is_file())) {
        return None;
    }
    entry.path().strip_prefix(root).ok().and_then(Path::to_str).filter(|rel| !rel.is_empty())
}

/// Those of `files` (relative to `root`) that the walk of `root` lists, in
/// their order: it reads only the directories on their way.
fn listed_among(root: &Path, files: &[String], cancel: &AtomicBool) -> Vec<String> {
    let wanted: HashSet<String> = files.iter().cloned().collect();
    let mut dirs: HashSet<String> = HashSet::new();
    for f in files {
        let mut p = f.as_str();
        while let Some(i) = p.rfind('/') {
            p = &p[..i];
            if !dirs.insert(p.to_string()) {
                break;
            }
        }
    }
    let base = root.to_path_buf();
    let keep = move |e: &ignore::DirEntry| {
        e.depth() == 0 || e.path().strip_prefix(&base).ok().and_then(Path::to_str).is_some_and(|rel| dirs.contains(rel) || wanted.contains(rel))
    };
    let mut listed = HashSet::new();
    for entry in walker_keeping(root, keep).build() {
        if cancel.load(Atomic::Relaxed) {
            return Vec::new();
        }
        if let Ok(entry) = entry
            && let Some(rel) = listable(&entry, root)
        {
            listed.insert(rel.to_string());
        }
    }
    let mut out = Vec::new();
    for f in files {
        if listed.remove(f) {
            out.push(f.clone());
        }
    }
    out
}

fn walk(root: &Path, shared: &Arc<Shared>, wake: &Arc<dyn Fn() + Send + Sync>, skip: &HashSet<String>) {
    let walker = walker(root).build_parallel();
    walker.run(|| {
        let mut batch = Batch { paths: Vec::new(), shared: shared.clone(), wake: wake.clone() };
        Box::new(move |entry| {
            if batch.shared.cancel.load(Atomic::Relaxed) {
                return WalkState::Quit;
            }
            let Ok(entry) = entry else {
                return WalkState::Continue;
            };
            let Some(rel) = listable(&entry, root) else {
                return WalkState::Continue;
            };
            // Listed first already.
            if !skip.is_empty() && skip.contains(rel) {
                batch.shared.walked.lock().unwrap().push(rel.to_owned());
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
    /// Without spaces, in lowercase, when the query is ASCII.
    bytes: Vec<u8>,
    /// The same as typed: an uppercase letter prefers its own case.
    typed: Vec<u8>,
    /// Without spaces, in lowercase, when it is not.
    chars: Vec<char>,
    typed_chars: Vec<char>,
    /// Some lowercase character of it is not ASCII: no ASCII path has it.
    wide: bool,
    /// The query has a `/`: no preference for the file name.
    path: bool,
}

impl Query {
    pub fn new(text: &str) -> Query {
        let path = text.contains('/');
        if text.is_ascii() {
            let typed: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
            let bytes = typed.iter().map(u8::to_ascii_lowercase).collect();
            return Query { bytes, typed, path, ..Query::default() };
        }
        let typed_chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let chars: Vec<char> = typed_chars.iter().map(|&c| c.fold()).collect();
        let wide = !chars.iter().all(char::is_ascii);
        Query { chars, typed_chars, wide, path, ..Query::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty() && self.chars.is_empty()
    }

    /// Query characters, as matched.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.bytes.len() + self.chars.len()
    }
}

/// What a path is matched in: bytes when the query is ASCII (an ASCII
/// character only ever meets an ASCII byte, so matches stay on character
/// boundaries), characters otherwise.
trait Unit: Copy + PartialEq {
    /// In lowercase.
    fn fold(self) -> Self;
    fn class(self) -> Class;
    fn is_upper(self) -> bool;
}

impl Unit for u8 {
    #[inline(always)]
    fn fold(self) -> u8 {
        self.to_ascii_lowercase()
    }

    #[inline(always)]
    fn class(self) -> Class {
        class(self)
    }

    #[inline(always)]
    fn is_upper(self) -> bool {
        self.is_ascii_uppercase()
    }
}

impl Unit for char {
    fn fold(self) -> char {
        if self.is_ascii() {
            return self.to_ascii_lowercase();
        }
        // Simple folding: a character whose lowercase is several (İ) stays.
        let mut lower = self.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(c), None) => c,
            _ => self,
        }
    }

    fn class(self) -> Class {
        if self.is_ascii() {
            class(self as u8)
        } else if self.is_uppercase() {
            Class::Upper
        } else if self.is_lowercase() {
            Class::Lower
        } else if self.is_whitespace() {
            Class::Delimiter
        } else {
            Class::Other
        }
    }

    fn is_upper(self) -> bool {
        self.is_uppercase()
    }
}

/// Extra for query character `i` on `p` when it was typed in uppercase
/// and `p` is that very letter.
#[inline(always)]
fn cased<U: Unit>(typed: &[U], i: usize, p: U) -> i32 {
    if p.is_upper() && typed[i] == p { BONUS_CASE } else { 0 }
}

/// Smallest window `first..=last` of `path` that can hold the match of
/// `q`, or `None` when it is not a subsequence of it.
fn window<U: Unit>(q: &[U], path: &[U]) -> Option<(usize, usize)> {
    let mut i = 0;
    let mut first = 0;
    for (j, &p) in path.iter().enumerate() {
        if q[i] == p.fold() {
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
        if q[i - 1] == path[j].fold() {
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
    /// The path's characters and their byte offsets, for a query that is
    /// not ASCII.
    chars: Vec<char>,
    offsets: Vec<usize>,
}

/// Score of `query` against `path`, whose file name starts at `name`;
/// `None` when it does not match. Higher is better.
pub fn score(query: &Query, path: &str, name: usize, scratch: &mut Scratch) -> Option<i32> {
    matched::<false>(query, path, name, scratch).map(|(s, _)| s)
}

/// The byte offsets of `path` that the best match uses, for highlighting:
/// each the start of a character.
pub fn positions(query: &Query, path: &str, name: usize) -> Vec<usize> {
    let mut scratch = Scratch::default();
    matched::<true>(query, path, name, &mut scratch).map_or_else(Vec::new, |(_, p)| p)
}

fn matched<const TRACE: bool>(query: &Query, path: &str, name: usize, s: &mut Scratch) -> Option<(i32, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    if query.chars.is_empty() {
        return run::<u8, TRACE>(&query.bytes, &query.typed, query.path, path.as_bytes(), name, s);
    }
    if query.wide && path.is_ascii() {
        return None;
    }
    let (mut chars, mut offsets) = (std::mem::take(&mut s.chars), std::mem::take(&mut s.offsets));
    chars.clear();
    offsets.clear();
    let mut name_at = None;
    for (at, c) in path.char_indices() {
        if at >= name && name_at.is_none() {
            name_at = Some(chars.len());
        }
        chars.push(c);
        offsets.push(at);
    }
    let name_at = name_at.unwrap_or(chars.len());
    let found = run::<char, TRACE>(&query.chars, &query.typed_chars, query.path, &chars, name_at, s)
        .map(|(score, pos)| (score, pos.into_iter().map(|k| offsets[k]).collect()));
    s.chars = chars;
    s.offsets = offsets;
    found
}

/// The match as a table of query characters by path units inside the
/// window that can hold it: `score[i][j]` is the best score with query
/// character `i` at unit `j`. Positions are indices into `path`.
fn run<U: Unit, const TRACE: bool>(q: &[U], typed: &[U], whole: bool, path: &[U], name: usize, s: &mut Scratch) -> Option<(i32, Vec<usize>)> {
    let (first, last) = window(q, path)?;
    let w = last + 1 - first;
    let win = &path[first..=last];
    s.bonus.clear();
    let mut prev = if first == 0 { Class::Slash } else { path[first - 1].class() };
    for (j, &b) in win.iter().enumerate() {
        let cur = b.class();
        let name_bonus = if !whole && first + j >= name { BONUS_NAME } else { 0 };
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
        if q[0] == b.fold() {
            s.score[j] = SCORE_MATCH + s.bonus[j] * FIRST_MULTIPLIER + cased(typed, 0, b);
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
            if j == 0 || qc != b.fold() {
                continue;
            }
            let hit = SCORE_MATCH + cased(typed, i, b);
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

/// What the finder looks for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    /// Files by name (⌘P).
    #[default]
    Files,
    /// Text in the files (⌘⇧F).
    Text,
}

/// Bonus of a recently opened file over the plain score, by how recent it
/// is: enough to win ties and near ties, not to beat a clearly better match.
fn recent_bonus(rank: usize) -> i32 {
    (8 - rank as i32 / 4).max(2)
}

/// `files` without repeats, first place kept, as many as `ranks` can
/// count.
fn unique(files: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    files.iter().filter(|f| seen.insert(f.as_str())).take(u8::MAX as usize - 1).cloned().collect()
}

/// The search in files of the finder.
#[derive(Default)]
struct Text {
    search: Option<search::Search>,
    /// What `lines` are for.
    searched: Option<(String, search::Options)>,
    lines: Vec<search::Line>,
    /// Files with matches, matches capped, a bad pattern.
    files: usize,
    capped: bool,
    error: Option<String>,
    /// The search waits for the listing to end, to search what it lists.
    waiting: bool,
}

/// The finder open in a window.
pub struct Finder {
    pub root: PathBuf,
    pub query: String,
    /// IME composition, matched as if typed after the query.
    pub preedit: String,
    pub mode: Mode,
    /// The toggles of text mode.
    pub options: search::Options,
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
    /// The selection was moved by hand: it stays on its file while the
    /// list grows, instead of on the best match.
    moved: bool,
    pub scroll: usize,
    /// Trackpad scrolling not yet worth a whole row, in pixels.
    pub scroll_px: f64,
    /// Changes whenever what the list shows changes, apart from the
    /// selection and the scroll position.
    pub rev: u64,
    /// Files opened from here before, by how recently (0 the last one).
    recent: HashMap<String, usize>,
    /// For each path of the listing, 1 + its rank among the recent files,
    /// 0 for others; empty without recent files.
    ranks: Vec<u8>,
    grep: Text,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Finder {
    /// Opens on `root`, showing `cached` (a listing of it from before, and
    /// whether it stopped at `MAX_FILES`) at once while a new scan brings
    /// it up to date.
    #[cfg(test)]
    pub fn new(root: PathBuf, cached: Option<(Arc<Index>, bool)>, wake: impl Fn() + Send + Sync + 'static) -> Finder {
        Finder::with_recent(root, cached, &[], wake)
    }

    /// The same, with the files opened from here before (see
    /// `set_recent`). Without a cached listing, those the scan will list
    /// lead at once, before it has found them: the scan checks them first.
    pub fn with_recent(root: PathBuf, cached: Option<(Arc<Index>, bool)>, recent: &[String], wake: impl Fn() + Send + Sync + 'static) -> Finder {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let seeds = if cached.is_none() { unique(recent) } else { Vec::new() };
        let scan = Scan::start(root.clone(), seeds, {
            let wake = wake.clone();
            move || wake()
        });
        let fresh = cached.is_some().then(Index::default);
        let (index, capped) = cached.unwrap_or_default();
        let mut f = Finder {
            root,
            query: String::new(),
            preedit: String::new(),
            mode: Mode::Files,
            options: search::Options::default(),
            index,
            scan: Some(scan),
            fresh,
            capped,
            matches: Vec::new(),
            matched_for: None,
            matched_upto: 0,
            top: Vec::new(),
            selected: 0,
            moved: false,
            scroll: 0,
            scroll_px: 0.0,
            rev: 0,
            recent: HashMap::new(),
            ranks: Vec::new(),
            grep: Text::default(),
            wake,
        };
        f.set_recent(recent);
        f
    }

    /// Files opened from here before, most recent first: they lead the
    /// list while the query is empty and rank a little higher otherwise.
    /// A file listed twice keeps its first place.
    pub fn set_recent(&mut self, files: &[String]) {
        self.recent = unique(files).into_iter().enumerate().map(|(i, f)| (f, i)).collect();
        self.ranks.clear();
        self.matched_for = None;
        self.refilter();
    }

    pub fn is_recent(&self, path: &str) -> bool {
        self.recent.contains_key(path)
    }

    /// Recent files the finished listing does not have: gone, or ignored
    /// now. None while listing or when the listing stopped at its limit.
    pub fn gone_recent(&self) -> Vec<String> {
        if self.scan.is_some() || self.capped || self.recent.is_empty() {
            return Vec::new();
        }
        let mut left: HashMap<&str, ()> = self.recent.keys().map(|k| (k.as_str(), ())).collect();
        for i in 0..self.index.len() {
            if left.remove(self.index.path(i)).is_some() && left.is_empty() {
                break;
            }
        }
        left.into_keys().map(str::to_string).collect()
    }

    /// Brings `ranks` up to the listing: each path is looked up once.
    fn rank(&mut self) {
        if self.recent.is_empty() {
            return;
        }
        for i in self.ranks.len()..self.index.len() {
            let rank = self.recent.get(self.index.path(i)).map_or(0, |&r| r as u8 + 1);
            self.ranks.push(rank);
        }
    }

    /// Adds the recent files' bonus to `hits`. With an empty query they
    /// come first, most recent first.
    fn boost(&self, hits: &mut [Hit], empty: bool) {
        if self.recent.is_empty() {
            return;
        }
        for h in hits {
            if let Some(&r) = self.ranks.get(h.index as usize)
                && r > 0
            {
                let rank = r as usize - 1;
                h.score += if empty { 1_000_000 - rank as i32 } else { recent_bonus(rank) };
            }
        }
    }

    /// Selects the row of `path` again after the list changed under it,
    /// else the row at `selected` or the last; the selection keeps its
    /// place in view.
    fn reselect(&mut self, path: Option<String>, selected: usize, scroll: usize) {
        let n = self.len();
        let row = path.and_then(|p| (0..n).find(|&r| self.path(r) == Some(p.as_str())));
        self.selected = row.unwrap_or(selected.min(n.saturating_sub(1)));
        let at = selected.saturating_sub(scroll);
        self.scroll = self.selected.saturating_sub(at).min(self.selected);
    }

    /// Switch between files and text, keeping the query.
    pub fn set_mode(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.selected = 0;
        self.moved = false;
        self.scroll = 0;
        self.scroll_px = 0.0;
        self.matched_for = None;
        self.refilter();
        self.rev += 1;
    }

    /// Flip a toggle of text mode with `f`, and search again.
    pub fn toggle(&mut self, f: impl FnOnce(&mut search::Options)) {
        f(&mut self.options);
        self.refilter();
        self.rev += 1;
    }

    /// Rows in the list.
    pub fn len(&self) -> usize {
        match self.mode {
            Mode::Files => self.top.len(),
            Mode::Text => self.grep.lines.len(),
        }
    }

    /// The matching lines of text mode.
    pub fn lines(&self) -> &[search::Line] {
        &self.grep.lines
    }

    /// Text mode is searching, or waiting for the listing to search it.
    pub fn searching(&self) -> bool {
        self.grep.search.is_some() || self.grep.waiting
    }

    /// Files with matches in text mode; its matches stopped at the limit.
    pub fn text_files(&self) -> usize {
        self.grep.files
    }

    pub fn text_capped(&self) -> bool {
        self.grep.capped
    }

    /// Why text mode's query is not a pattern.
    pub fn text_error(&self) -> Option<&str> {
        self.grep.error.as_deref()
    }

    /// Search again when the text or the toggles changed. A short query
    /// shows nothing.
    fn research(&mut self) {
        let text = self.text();
        let key = (text.clone(), self.options);
        if self.grep.searched.as_ref() == Some(&key) {
            return;
        }
        // Dropping the running search stops it.
        self.grep = Text { searched: Some(key), ..Text::default() };
        self.selected = 0;
        self.moved = false;
        self.scroll = 0;
        self.rev += 1;
        if text.chars().count() < search::MIN_QUERY {
            return;
        }
        // The files listed: those of the first scan once it ends (a walk
        // of their own would be a second one), of the cache meanwhile.
        if self.scan.is_some() && self.fresh.is_none() {
            if let Err(e) = search::matcher(&text, self.options) {
                self.grep.error = Some(e);
            } else {
                self.grep.waiting = true;
            }
            return;
        }
        match search::Search::start(self.root.clone(), &text, self.options, self.index.clone(), self.wake.clone()) {
            Ok(s) => self.grep.search = Some(s),
            Err(e) => self.grep.error = Some(e),
        }
    }

    /// Takes the lines the search found since the last call.
    fn poll_text(&mut self) {
        let Some(s) = self.grep.search.as_ref() else {
            return;
        };
        let done = s.done();
        if s.take(&mut self.grep.lines) || done {
            self.grep.files = s.files();
            self.grep.capped = s.capped();
            self.rev += 1;
        }
        if done {
            self.grep.search = None;
        }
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
    /// when the scan has just finished, for the next open to start from,
    /// with whether it stopped at `MAX_FILES`.
    pub fn poll(&mut self) -> Option<(Arc<Index>, bool)> {
        self.poll_text();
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
        // Recent files put first that the whole listing does not have are
        // gone or ignored now: they go. A listing that stopped at its
        // limit keeps them: they were checked as the walk lists files.
        let unlisted = if done && !capped { scan.unwalked() } else { HashSet::new() };
        if grew {
            self.refilter();
        }
        if !done {
            return None;
        }
        self.capped = capped;
        self.scan = None;
        let fresh = match self.fresh.take() {
            Some(fresh) => Some(fresh),
            None if !unlisted.is_empty() && !capped => {
                let mut kept = Index::default();
                (0..self.index.len()).map(|i| self.index.path(i)).filter(|p| !unlisted.contains(*p)).for_each(|p| kept.push(p));
                Some(kept)
            }
            None => None,
        };
        if let Some(fresh) = fresh {
            let (path, selected, scroll, moved) = (self.path(self.selected).map(str::to_string), self.selected, self.scroll, self.moved);
            self.index = Arc::new(fresh);
            self.ranks.clear();
            self.matched_for = None;
            self.refilter();
            if self.mode == Mode::Files && moved {
                self.reselect(path, selected, scroll);
                self.moved = true;
            }
        }
        if self.grep.waiting {
            self.grep.searched = None;
            self.refilter();
        }
        self.rev += 1;
        Some((self.index.clone(), self.capped))
    }

    /// Matches the text again where it or the listing changed, or, in
    /// text mode, searches again when the text changed.
    pub fn refilter(&mut self) {
        if self.mode == Mode::Text {
            self.research();
            return;
        }
        let text = self.text();
        let query = Query::new(&text);
        let len = self.index.len();
        let same = self.matched_for.as_deref().map(Query::new) == Some(query.clone());
        if same && self.matched_upto == len {
            // Spaces match nothing but show in the field.
            if self.matched_for.as_deref() != Some(text.as_str()) {
                self.matched_for = Some(text);
                self.rev += 1;
            }
            return;
        }
        self.rank();
        let empty = query.is_empty();
        let mut added = match_range(&query, &self.index, self.matched_upto.min(len)..len);
        self.boost(&mut added, empty);
        if same {
            // Only new paths: merge their best with the best so far. A
            // selection moved by hand stays on its file, else it stays on
            // the best match.
            let (path, selected, scroll) = (self.path(self.selected).map(str::to_string), self.selected, self.scroll);
            self.matches.extend_from_slice(&added);
            added.extend_from_slice(&self.top);
            self.top = best(&self.index, &mut added, LIMIT);
            if self.moved {
                self.reselect(path, selected, scroll);
            } else {
                self.selected = 0;
            }
        } else {
            let index = &*self.index;
            let narrower = self
                .matched_for
                .as_deref()
                .is_some_and(|old| !old.trim().is_empty() && text.starts_with(old));
            self.matches = if narrower {
                let mut kept = rematch(&query, index, &self.matches);
                self.boost(&mut kept, empty);
                kept.append(&mut added);
                kept
            } else {
                let mut all = match_range(&query, index, 0..len);
                self.boost(&mut all, empty);
                all
            };
            self.top = best(index, &mut self.matches, LIMIT);
            self.selected = 0;
            self.moved = false;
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

    /// Removes the last character as seen: a whole grapheme cluster.
    pub fn pop(&mut self) {
        use unicode_segmentation::UnicodeSegmentation;
        let end = self.query.grapheme_indices(true).next_back().map_or(0, |(i, _)| i);
        self.query.truncate(end);
        self.refilter();
    }

    /// Move the selection; `rows` is how many rows the list shows.
    pub fn step(&mut self, delta: isize, rows: usize) {
        let n = self.len() as isize;
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        self.moved = true;
        self.reveal(rows);
    }

    /// Scroll so the selection is in view, without empty rows at the end.
    pub fn reveal(&mut self, rows: usize) {
        let max = self.len().saturating_sub(rows);
        self.scroll = scroll_to(self.selected, self.scroll, rows).min(max);
    }

    /// Scroll the list by whole rows (positive: towards the end); the
    /// selection stays where it is.
    pub fn scroll_by(&mut self, rows_delta: i32, rows: usize) {
        let max = self.len().saturating_sub(rows) as i64;
        self.scroll = (self.scroll as i64 + rows_delta as i64).clamp(0, max) as usize;
    }

    /// Move the selection a page (`pages` of `rows` rows), stopping at the
    /// ends.
    pub fn page(&mut self, pages: isize, rows: usize) {
        let n = self.len();
        if n == 0 {
            return;
        }
        let to = self.selected as isize + pages * rows.max(1) as isize;
        self.selected = to.clamp(0, n as isize - 1) as usize;
        self.moved = true;
        self.reveal(rows);
    }

    /// Path of result `row`, relative to the root.
    pub fn path(&self, row: usize) -> Option<&str> {
        match self.mode {
            Mode::Files => self.top.get(row).map(|h| self.index.path(h.index as usize)),
            Mode::Text => self.grep.lines.get(row).map(|l| &*l.file),
        }
    }

    /// What result `row` opens: its path, and in text mode the line and
    /// column of the match.
    pub fn target(&self, row: usize) -> Option<(String, Option<(usize, usize)>)> {
        let path = self.path(row)?.to_string();
        let at = match self.mode {
            Mode::Files => None,
            Mode::Text => self.grep.lines.get(row).map(|l| (l.line, l.col)),
        };
        Some((path, at))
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
            assert_eq!(pos.len(), q.len(), "{query} {path}");
            assert!(pos.windows(2).all(|w| w[0] < w[1]));
            for (k, &p) in pos.iter().enumerate() {
                assert_eq!(q.bytes[k], path.as_bytes()[p].to_ascii_lowercase());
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
        let scan = Scan::start(root.to_path_buf(), Vec::new(), || {});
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
        let (listing, capped) = listing.expect("scan finished");
        assert!(!capped);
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
        let mut g = Finder::new(dir.clone(), Some((listing, false)), || {});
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

    /// A finder on `dir` whose listing is complete.
    fn listed(dir: &Path) -> Finder {
        let mut f = Finder::new(dir.to_path_buf(), None, || {});
        let deadline = Instant::now() + Duration::from_secs(10);
        while f.scanning() && Instant::now() < deadline {
            f.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        f
    }

    fn rows(f: &Finder) -> Vec<String> {
        (0..f.len()).map(|i| f.path(i).unwrap().to_string()).collect()
    }

    #[test]
    fn recent_files_lead_an_empty_query() {
        let dir = temp_dir("recent");
        for p in ["a.rs", "b.rs", "src/c.rs", "src/deep/d.rs", "gone.rs"] {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        std::fs::remove_file(dir.join("gone.rs")).unwrap();
        let mut f = listed(&dir);
        assert_eq!(rows(&f), ["a.rs", "b.rs", "src/c.rs", "src/deep/d.rs"]);
        f.set_recent(&["src/deep/d.rs".into(), "gone.rs".into(), "b.rs".into()]);
        // Most recent first, then the rest without them.
        assert_eq!(rows(&f), ["src/deep/d.rs", "b.rs", "a.rs", "src/c.rs"]);
        assert_eq!(f.selected, 0);
        assert!(f.is_recent("b.rs") && !f.is_recent("a.rs"));
        assert_eq!(f.gone_recent(), ["gone.rs"]);
        // The first Enter reopens the last file.
        assert_eq!(f.target(0), Some(("src/deep/d.rs".into(), None)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_files_win_ties_not_better_matches() {
        let dir = temp_dir("bonus");
        for p in ["src/main.rs", "app/main.rs", "mxaxixn.rs", "main.rs"] {
            let p = dir.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let mut f = listed(&dir);
        f.push("main");
        let before = rows(&f);
        assert_eq!(before[0], "main.rs");
        assert_eq!(before[1], "app/main.rs");
        // A tie: the recent one wins.
        f.set_recent(&["src/main.rs".into()]);
        assert_eq!(rows(&f), ["src/main.rs", "main.rs", "app/main.rs", "mxaxixn.rs"]);
        // Clearly worse: it stays behind, however recent.
        f.set_recent(&["mxaxixn.rs".into()]);
        assert_eq!(rows(&f), before);
        // The bonus shrinks with age but never goes.
        assert!(recent_bonus(0) > recent_bonus(40) && recent_bonus(49) > 0);
        assert!(recent_bonus(0) < SCORE_MATCH);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn modes_keep_the_query() {
        let dir = temp_dir("modes");
        let p = dir.join("src/lib.rs");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "one\nfn needle() {}\n").unwrap();
        std::fs::write(dir.join("needle.txt"), "nothing here\n").unwrap();
        let mut f = listed(&dir);
        f.push("needle");
        assert_eq!(rows(&f), ["needle.txt"]);
        f.set_mode(Mode::Text);
        assert_eq!(f.query, "needle");
        let deadline = Instant::now() + Duration::from_secs(10);
        while (f.searching() || f.len() == 0) && Instant::now() < deadline {
            f.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!f.searching());
        assert_eq!(rows(&f), ["src/lib.rs"]);
        assert_eq!(f.target(0), Some(("src/lib.rs".into(), Some((2, 4)))));
        assert_eq!(f.text_files(), 1);
        // A bad pattern says why, and shows nothing.
        f.push("(");
        f.toggle(|o| o.regex = true);
        assert!(f.text_error().is_some());
        assert_eq!(f.len(), 0);
        f.pop();
        f.set_mode(Mode::Files);
        assert_eq!(f.query, "needle");
        assert_eq!(rows(&f), ["needle.txt"]);
        // Too short to search.
        f.set_mode(Mode::Text);
        f.query = "n".into();
        f.refilter();
        assert!(!f.searching() && f.len() == 0 && f.text_error().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn page_keys_stop_at_the_ends() {
        let paths: Vec<String> = (0..30).map(|i| format!("f{i:02}")).collect();
        let dir = temp_dir("page");
        for p in &paths {
            std::fs::write(dir.join(p), "x").unwrap();
        }
        let mut f = listed(&dir);
        f.page(1, 9);
        assert_eq!((f.selected, f.scroll), (9, 1));
        f.page(5, 9);
        assert_eq!((f.selected, f.scroll), (29, 21));
        f.page(-1, 9);
        assert_eq!(f.selected, 20);
        f.page(-9, 9);
        assert_eq!((f.selected, f.scroll), (0, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Polls `f` until its scan ends; the listing.
    fn finish(f: &mut Finder) -> (Arc<Index>, bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(listing) = f.poll() {
                return listing;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("the scan did not end");
    }

    #[test]
    fn selection_stays_on_its_file_when_the_rescan_ends() {
        let dir = temp_dir("rescan");
        for i in 0..30 {
            std::fs::write(dir.join(format!("f{i:02}.rs")), "x").unwrap();
        }
        let listing = finish(&mut Finder::new(dir.clone(), None, || {}));
        // A file that sorts first arrives with the rescan: written before the
        // rescan starts, so a fast scan cannot miss it.
        std::fs::write(dir.join("f.rs"), "x").unwrap();
        let mut g = Finder::new(dir.clone(), Some(listing), || {});
        g.push("f");
        for _ in 0..5 {
            g.step(1, 10);
        }
        assert_eq!(g.selected, 5);
        let chosen = g.target(g.selected).unwrap();
        finish(&mut g);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(g.target(g.selected), Some(chosen));
        assert_eq!(g.selected, 6);
        assert!(g.scroll <= g.selected && g.selected < g.scroll + 10);
    }

    #[test]
    fn spaces_typed_or_deleted_change_what_shows() {
        let dir = temp_dir("space");
        std::fs::write(dir.join("ab.rs"), "x").unwrap();
        let mut f = listed(&dir);
        f.push("ab");
        let rev = f.rev;
        f.push(" ");
        assert_eq!(f.query, "ab ");
        assert_ne!(f.rev, rev);
        let rev = f.rev;
        f.pop();
        assert_eq!(f.query, "ab");
        assert_ne!(f.rev, rev);
        let rev = f.rev;
        f.preedit = " ".into();
        f.refilter();
        assert_ne!(f.rev, rev);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backspace_removes_a_whole_character() {
        let mut f = Finder::new(PathBuf::from("/nonexistent-nyx-finder"), Some((Arc::new(Index::default()), false)), || {});
        for (typed, left) in [("a👍🏽", "a"), ("b🇻🇳", "b"), ("ce\u{301}", "c"), ("d\r\n", "d"), ("é", "")] {
            f.query = typed.into();
            f.pop();
            assert_eq!(f.query, left, "{typed:?}");
        }
        f.pop();
        assert_eq!(f.query, "");
    }

    #[test]
    fn the_last_file_opened_leads_from_the_first_open() {
        let dir = temp_dir("recent-first");
        for d in 0..40 {
            std::fs::create_dir_all(dir.join(format!("a{d:02}"))).unwrap();
            for i in 0..100 {
                std::fs::write(dir.join(format!("a{d:02}/f{i}.rs")), "x").unwrap();
            }
        }
        std::fs::create_dir_all(dir.join("zz/deep")).unwrap();
        std::fs::write(dir.join("zz/deep/last.rs"), "x").unwrap();
        std::fs::write(dir.join(".gitignore"), "ignored.rs\n").unwrap();
        std::fs::write(dir.join("ignored.rs"), "x").unwrap();
        let recent = ["zz/deep/last.rs".into(), "gone.rs".into(), "ignored.rs".into()];
        let mut f = Finder::with_recent(dir.clone(), None, &recent, || {});
        // The first rows to arrive, before the walk has found anything:
        // the recent files the walk lists, not the ignored one.
        let deadline = Instant::now() + Duration::from_secs(10);
        while f.total() == 0 && Instant::now() < deadline {
            f.poll();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(f.index().path(0), "zz/deep/last.rs");
        assert_eq!(f.target(0), Some(("zz/deep/last.rs".to_string(), None)));
        let (listing, _) = finish(&mut f);
        let paths: Vec<&str> = (0..listing.len()).map(|i| listing.path(i)).collect();
        let _ = std::fs::remove_dir_all(&dir);
        // Listed once; one the listing does not have is not kept.
        assert_eq!(paths.iter().filter(|p| **p == "zz/deep/last.rs").count(), 1);
        assert!(!paths.contains(&"ignored.rs"));
        assert_eq!(paths.len(), 4002);
        assert_eq!(f.target(0), Some(("zz/deep/last.rs".to_string(), None)));
        assert_eq!(f.gone_recent().len(), 2);
    }

    #[test]
    fn fifos_are_not_listed() {
        let dir = temp_dir("fifo");
        std::fs::write(dir.join("a.rs"), "x").unwrap();
        assert!(std::process::Command::new("mkfifo").arg(dir.join("pipe")).status().unwrap().success());
        std::os::unix::fs::symlink(dir.join("pipe"), dir.join("pipe-link")).unwrap();
        std::os::unix::fs::symlink(dir.join("a.rs"), dir.join("a-link")).unwrap();
        let paths = scan_all(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(paths, ["a-link", "a.rs"]);
    }

    #[test]
    fn a_capped_listing_stays_capped_when_opened_again() {
        let dir = temp_dir("capped");
        std::fs::write(dir.join("a.rs"), "x").unwrap();
        let mut index = Index::default();
        index.push("a.rs");
        let g = Finder::new(dir.clone(), Some((Arc::new(index), true)), || {});
        assert!(g.capped());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_search_waits_for_the_first_listing() {
        let dir = temp_dir("wait");
        for i in 0..50 {
            std::fs::write(dir.join(format!("f{i}.txt")), "needle\n").unwrap();
        }
        let mut f = Finder::new(dir.clone(), None, || {});
        f.set_mode(Mode::Text);
        f.push("needle");
        assert!(f.searching());
        f.push("(");
        f.toggle(|o| o.regex = true);
        assert!(f.text_error().is_some() && !f.searching());
        f.pop();
        finish(&mut f);
        let deadline = Instant::now() + Duration::from_secs(10);
        while f.searching() && Instant::now() < deadline {
            f.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(f.len(), 50);
        assert_eq!(f.text_files(), 50);
    }

    #[test]
    fn untouched_selection_stays_on_the_best_match_while_the_scan_streams() {
        let dir = temp_dir("untouched");
        std::fs::create_dir_all(dir.join("zz")).unwrap();
        std::fs::write(dir.join("zz/mxaxixn.rs"), "x").unwrap();
        std::fs::write(dir.join("main.rs"), "x").unwrap();
        // The weak match is recent, so it is listed before the walk.
        let mut f = Finder::with_recent(dir.clone(), None, &["zz/mxaxixn.rs".into()], || {});
        f.push("main");
        finish(&mut f);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(f.path(0), Some("main.rs"), "the better match ranks first");
        assert_eq!(f.target(f.selected), Some(("main.rs".to_string(), None)), "Return opens the best match");
    }

    /// The same, step by step: paths arrive while a query is typed. The
    /// selection stays on the best match until it is moved, then on its
    /// file.
    #[test]
    fn the_selection_follows_its_file_only_once_moved() {
        let mut f = Finder::new(PathBuf::from("/nonexistent-nyx-finder"), Some((Arc::new(Index::default()), false)), || {});
        let arrive = |f: &mut Finder, p: &str| {
            Arc::make_mut(&mut f.index).push(p);
            f.refilter();
        };
        f.push("main");
        arrive(&mut f, "zz/mxaxixn.rs");
        assert_eq!(f.path(f.selected), Some("zz/mxaxixn.rs"));
        arrive(&mut f, "main.rs");
        assert_eq!((f.selected, f.path(0)), (0, Some("main.rs")));
        f.step(1, 10);
        assert_eq!(f.path(f.selected), Some("zz/mxaxixn.rs"));
        arrive(&mut f, "src/main.rs");
        assert_eq!(f.path(f.selected), Some("zz/mxaxixn.rs"));
        // A new query starts over at the best match.
        f.push(".");
        arrive(&mut f, "main.c");
        assert_eq!(f.selected, 0);
    }

    #[test]
    fn a_recent_file_listed_twice_keeps_its_first_rank() {
        let dir = temp_dir("dup-recent");
        for n in ["a.rs", "b.rs", "c.rs"] {
            std::fs::write(dir.join(n), "x").unwrap();
        }
        let mut f = listed(&dir);
        f.set_recent(&["a.rs".into(), "b.rs".into(), "a.rs".into()]);
        let order = rows(&f);
        let mut g = Finder::with_recent(dir.clone(), None, &["a.rs".into(), "a.rs".into(), "b.rs".into()], || {});
        let (listing, _) = finish(&mut g);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(order, ["a.rs", "b.rs", "c.rs"]);
        assert_eq!(rows(&g), ["a.rs", "b.rs", "c.rs"]);
        assert_eq!(listing.len(), 3, "listed once");
    }

    /// A recent file named in another case than on disk (the disk may
    /// ignore case) is not listed beside the real one, and is forgotten.
    #[test]
    fn a_recent_file_in_another_case_is_not_listed_twice() {
        let dir = temp_dir("case-recent");
        std::fs::write(dir.join("readme.md"), "x").unwrap();
        let mut f = Finder::with_recent(dir.clone(), None, &["README.md".into(), "readme.md".into()], || {});
        let (listing, _) = finish(&mut f);
        let _ = std::fs::remove_dir_all(&dir);
        let paths: Vec<&str> = (0..listing.len()).map(|i| listing.path(i)).collect();
        assert_eq!(paths, ["readme.md"]);
        assert_eq!(f.gone_recent(), ["README.md"]);
    }

    #[test]
    fn a_non_ascii_query_does_not_match_across_characters() {
        // "é" is C3 A9; "ã©" is C3 A3 C2 A9.
        assert_eq!(sc("é", "ã©.txt"), None);
        let q = Query::new("é");
        let pos = positions(&q, "ã©.txt", 0);
        assert!(pos.iter().all(|&p| "ã©.txt".is_char_boundary(p)), "{pos:?}");
        // Matches and highlights fall on whole characters.
        let path = "docs/ünïcode/résumé.md";
        let name = path.rfind('/').unwrap() + 1;
        let pos = positions(&Query::new("résumé"), path, name);
        assert_eq!(pos.iter().map(|&p| &path[p..p + path[p..].chars().next().unwrap().len_utf8()]).collect::<String>(), "résumé");
        assert!(pos.iter().all(|&p| p >= name));
        let pos = positions(&Query::new("ü/r"), path, name);
        assert_eq!(pos, [5, 14, 15]);
        // An ASCII query on a path that is not ASCII.
        assert_eq!(positions(&Query::new("rsm"), path, name), [15, 18, 24]);
    }

    #[test]
    fn case_is_ignored_beyond_ascii() {
        assert!(sc("école", "École.md").is_some());
        assert!(sc("École", "école.md").is_some());
        assert!(sc("ÜBER", "über.txt").is_some());
        assert!(sc("straße", "STRASSE").is_none(), "simple folding only");
        // The case typed counts a little more here too.
        assert_eq!(ranked(&["école.md", "École.md"], "Éc"), ["École.md", "école.md"]);
    }

    /// After any run of typing, deleting and composing, the finder shows
    /// exactly the best `LIMIT` of a from-scratch match of its listing
    /// (recent bonus included), whether the listing came from a cache, a
    /// first scan with recent files put first, or both.
    #[test]
    fn top_is_always_a_fresh_match_of_the_listing() {
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let names = ["main", "mod", "lib", "Read_me", "a-b", "x.y", "src", "Main", "dir", "ab", "Été", "été"];
        let exts = ["rs", "md", "txt", ""];
        for round in 0..6 {
            let dir = temp_dir(&format!("prop-{round}"));
            let mut made = Vec::new();
            for _ in 0..(40 + rnd(400)) {
                let depth = rnd(3);
                let mut p = String::new();
                for _ in 0..depth {
                    p.push_str(names[rnd(names.len())]);
                    p.push('/');
                }
                p.push_str(names[rnd(names.len())]);
                let e = exts[rnd(exts.len())];
                if !e.is_empty() {
                    p.push('.');
                    p.push_str(e);
                }
                if let Some(parent) = Path::new(&p).parent() {
                    let _ = std::fs::create_dir_all(dir.join(parent));
                }
                if std::fs::write(dir.join(&p), "x").is_ok() {
                    made.push(p);
                }
            }
            std::fs::write(dir.join(".gitignore"), "*.txt\n").unwrap();
            let mut recent: Vec<String> = Vec::new();
            for _ in 0..rnd(12) {
                let r = if rnd(3) == 0 { format!("gone{}.rs", rnd(5)) } else { made[rnd(made.len())].clone() };
                recent.push(r);
            }
            let cached = if rnd(2) == 0 { Some(finish(&mut Finder::new(dir.clone(), None, || {}))) } else { None };
            let mut f = Finder::with_recent(dir.clone(), cached, &recent, || {});
            let unique = unique(&recent);
            let alphabet: Vec<char> = "mainrsdlb/._ M-éxÉ".chars().collect();
            for step in 0..120 {
                match rnd(6) {
                    0..=2 => f.push(&alphabet[rnd(alphabet.len())].to_string()),
                    3 => f.pop(),
                    4 => {
                        f.preedit = alphabet[rnd(alphabet.len())].to_string();
                        f.refilter();
                    }
                    _ => {
                        f.preedit.clear();
                        f.refilter();
                    }
                }
                if step % 7 == 0 {
                    f.poll();
                }
                let index = f.index();
                let query = Query::new(&f.text());
                let mut want = match_range(&query, index, 0..index.len());
                for h in &mut want {
                    if let Some(r) = unique.iter().position(|p| p == index.path(h.index as usize)) {
                        h.score += if query.is_empty() { 1_000_000 - r as i32 } else { recent_bonus(r) };
                    }
                }
                let want: Vec<&str> = best(index, &mut want, LIMIT).iter().map(|h| index.path(h.index as usize)).collect();
                let got: Vec<&str> = f.top.iter().map(|h| index.path(h.index as usize)).collect();
                assert_eq!(got, want, "round {round} step {step} query {:?}", f.text());
                assert_eq!(f.matched(), match_range(&query, index, 0..index.len()).len());
                assert!(f.top.is_empty() || f.selected < f.top.len());
                if !f.moved {
                    assert_eq!(f.selected, 0, "round {round} step {step}");
                }
            }
            if f.scanning() {
                finish(&mut f);
            }
            let paths: Vec<&str> = (0..f.index().len()).map(|i| f.index().path(i)).collect();
            let set: HashSet<&str> = paths.iter().copied().collect();
            assert_eq!(set.len(), paths.len(), "round {round}: a path listed twice");
            assert!(paths.iter().all(|p| !p.ends_with(".txt") && !p.starts_with("gone")), "round {round}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// A root that is a symlink to a directory is listed through the link
    /// (a pane's directory reported by OSC 7 can be one), and its recent
    /// files are not forgotten.
    #[test]
    fn a_symlinked_root_is_listed_and_keeps_its_recent_files() {
        let real = temp_dir("real-root");
        let link = real.with_file_name(format!("nyx-finder-link-root-{}", std::process::id()));
        let _ = std::fs::remove_file(&link);
        std::fs::create_dir_all(real.join("src")).unwrap();
        std::fs::write(real.join("src/a.rs"), "x").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut f = Finder::with_recent(link.clone(), None, &["src/a.rs".into()], || {});
        finish(&mut f);
        let gone = f.gone_recent();
        let total = f.total();
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&real);
        assert_eq!(total, 1);
        assert!(gone.is_empty(), "{gone:?}");
    }

    /// Text mode on a root that cannot be listed still ends its search:
    /// "searching…" does not stay.
    #[test]
    fn text_search_ends_when_the_root_cannot_be_listed() {
        let mut f = Finder::with_recent(PathBuf::from("/nonexistent-nyx-finder-root"), None, &["a.rs".into()], || {});
        f.set_mode(Mode::Text);
        f.push("needle");
        assert!(f.searching());
        let deadline = Instant::now() + Duration::from_secs(10);
        while f.searching() && Instant::now() < deadline {
            f.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!f.searching());
        assert_eq!(f.len(), 0);
    }

    /// Times of an empty-query refilter with 50 recent files on 500,000
    /// paths. Run with `cargo test --release boost_cost -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn boost_cost() {
        let mut index = Index::default();
        for k in 0..500_000 {
            index.push(&format!("src/dir{}/sub{}/file{k}.rs", k % 97, k % 13));
        }
        let recent: Vec<String> = (0..50).map(|k| format!("src/dir{}/sub{}/file{k}.rs", k % 97, k % 13)).collect();
        let mut f = Finder::new(PathBuf::from("/nonexistent-nyx-finder"), Some((Arc::new(index), false)), || {});
        for (label, list) in [("no recents", Vec::new()), ("50 recents", recent)] {
            f.set_recent(&list);
            let mut times = Vec::new();
            for _ in 0..5 {
                f.matched_for = None;
                let t = Instant::now();
                f.refilter();
                times.push(t.elapsed());
            }
            times.sort();
            println!("{label}: empty query refilter {:?}", times[2]);
        }
    }

    /// Match times on a made-up tree of 500,000 paths, the most listed:
    /// the median of 7 runs, on all threads and on one. Run with
    /// `cargo test --release --bin nyx finder_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn finder_speed() {
        let dirs = ["src", "crates/nyx-vt/src", "crates/nyx-pty/src", "docs", "tests/fixtures", "vendor/winit/src/platform_impl/macos", "node_modules/@scope/package/lib", "assets/icons/dark"];
        let words = ["main", "render", "terminal", "finder", "config", "session", "parser", "window", "input", "status", "scene", "event"];
        let exts = ["rs", "md", "toml", "json", "ts", "png"];
        let mut index = Index::default();
        let mut k = 0usize;
        while index.len() < MAX_FILES {
            let d = dirs[k % dirs.len()];
            let w1 = words[(k / 7) % words.len()];
            let w2 = words[(k / 3) % words.len()];
            let e = exts[k % exts.len()];
            // A few names that are not ASCII, as in real trees.
            let accent = if k.is_multiple_of(50) { "_résumé" } else { "" };
            index.push(&format!("{d}/{w1}_{}/{w2}{accent}{k}.{e}", k % 97));
            k += 1;
        }
        let median = |mut t: Vec<f64>| {
            t.sort_by(f64::total_cmp);
            t[t.len() / 2]
        };
        for query in ["", "m", "main", "src/main", "rndr", "termcfg", "zzz", "ParserWindow", "résumé", "RÉSUMÉ"] {
            let q = Query::new(query);
            let (mut multi, mut single) = (Vec::new(), Vec::new());
            let mut n = 0;
            for _ in 0..7 {
                let start = Instant::now();
                let mut hits = match_range(&q, &index, 0..index.len());
                best(&index, &mut hits, LIMIT);
                multi.push(start.elapsed().as_secs_f64() * 1000.0);
                n = hits.len();
                let start = Instant::now();
                let mut scratch = Scratch::default();
                let one = (0..index.len()).filter(|&i| score(&q, index.path(i), index.name_start(i), &mut scratch).is_some()).count();
                single.push(start.elapsed().as_secs_f64() * 1000.0);
                assert_eq!(one, n);
            }
            println!("{query:>14}: {n:>7} matches, with top {:>7.2} ms, one thread {:>7.2} ms", median(multi), median(single));
        }
    }
}
