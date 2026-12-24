use std::cmp::Ordering;
use std::ops::Range;
use std::sync::OnceLock;

use super::*;

// Scores, as in fzf.
pub(super) const SCORE_MATCH: i32 = 16;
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
    pub(super) bytes: Vec<u8>,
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
    pub(super) fn len(&self) -> usize {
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
pub(super) fn order(index: &Index, a: &Hit, b: &Hit) -> Ordering {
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
pub(super) const PARALLEL_FROM: usize = 16_384;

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
