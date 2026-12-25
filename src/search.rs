//! Search in files (⌘⇧F): the lines under a directory that contain the
//! query, found on background threads with ripgrep's libraries.
//!
//! Files are those the finder lists (`.gitignore` and the like honoured,
//! `.git` and `~/Library` at home skipped), in path order. Only regular
//! files are opened: FIFOs, sockets and devices are skipped, and so are
//! binary files and files over `MAX_FILE_BYTES`. Several threads search files
//! side by side, but results are handed over in path order, then line
//! order, so rows only ever append while the search runs. It stops at
//! `MAX_MATCHES` matching lines.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use grep_matcher::Matcher;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};

use crate::finder::Index;

/// Shortest query searched for.
pub const MIN_QUERY: usize = 2;
/// Most matching lines; the search stops there.
pub const MAX_MATCHES: usize = 5000;
/// Larger files are skipped.
pub const MAX_FILE_BYTES: u64 = 16 << 20;
/// Wait after the last key before searching.
const DEBOUNCE: Duration = Duration::from_millis(40);
/// Bytes of a line shown, and of it shown before the first match.
const SHOWN: usize = 180;
const BEFORE: usize = 40;
/// Matches highlighted in one line.
const MAX_HITS: usize = 32;
/// How far ahead of the first file not handed over a file may begin. Far, as
/// a file without matches costs next to nothing to keep: the threads need
/// about half a second for as many, more than for one large file.
const WINDOW: usize = 1 << 14;

/// The toggles: ⌥C, ⌥W, ⌥R.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    /// Match case; otherwise smart case (an uppercase letter turns it on).
    pub case: bool,
    /// Whole words only.
    pub word: bool,
    /// The query is a regular expression; otherwise literal text.
    pub regex: bool,
}

/// A matching line.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Path relative to the root.
    pub file: Arc<str>,
    /// From 1.
    pub line: usize,
    /// Of the first match, in characters, from 1.
    pub col: usize,
    /// The line as shown: trimmed around the first match, `…` where cut.
    pub text: String,
    /// The matches in `text`, as byte ranges.
    pub hits: Vec<Range<usize>>,
}

/// The matcher for `query`, or why it is not one (a bad regex).
pub fn matcher(query: &str, opts: Options) -> Result<RegexMatcher, String> {
    let mut b = RegexMatcherBuilder::new();
    b.line_terminator(Some(b'\n')).fixed_strings(!opts.regex).word(opts.word);
    if opts.case {
        b.case_insensitive(false);
    } else {
        b.case_smart(true);
    }
    b.build(query).map_err(|e| {
        // The regex crate's message spans lines, with the pattern drawn
        // above a caret: keep the last line, which says what is wrong.
        let text = e.to_string();
        let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("invalid pattern");
        last.trim().trim_start_matches("error: ").to_string()
    })
}

/// What the search threads share with the finder.
#[derive(Default)]
struct Shared {
    out: Mutex<Out>,
    cancel: AtomicBool,
    done: AtomicBool,
    /// A wake-up was sent and `take` has not run since.
    woken: AtomicBool,
    /// `Out::next` moved on, or the search was stopped.
    moved: Condvar,
}

/// Results in order, and those waiting for files before them.
///
/// However long the file `next` takes, what is kept is bounded, as the files
/// after it begin only when [`Shared::may_begin`] lets them:
///
/// - Files being searched or waiting in `early`, also those without a match:
///   at most `WINDOW`, 16,384.
/// - Lines: fewer than `MAX_MATCHES` waited when the last of those files
///   began, and each of the 12 threads has at most one file of
///   `MAX_MATCHES` in hand. `ready` gets no more than `MAX_MATCHES` in the
///   whole search. So at most 4,999 + 12 × 5,000 + 5,000 = 69,999 lines.
#[derive(Default)]
struct Out {
    ready: Vec<Line>,
    /// The next file whose results can be handed over.
    next: usize,
    early: BTreeMap<usize, Vec<Line>>,
    /// Lines in `early`.
    waiting: usize,
    /// Threads that wait in `may_begin`.
    blocked: usize,
    /// Lines and files with matches handed over so far.
    lines: usize,
    files: usize,
    capped: bool,
}

impl Shared {
    /// Waits until file `i` may be searched; false once the search was
    /// stopped. The file `next` always may, so the one all others wait for
    /// never waits itself. A file after it has to be less than `window` ahead,
    /// and only while fewer than `MAX_MATCHES` lines wait: that many end the
    /// search as soon as they can be handed over, without another file.
    fn may_begin(&self, i: usize, window: usize) -> bool {
        let mut o = self.out.lock().unwrap();
        while !self.cancel.load(Ordering::Relaxed) {
            if i == o.next || (i < o.next + window && o.waiting < MAX_MATCHES) {
                return true;
            }
            o.blocked += 1;
            o = self.moved.wait(o).unwrap();
            o.blocked -= 1;
        }
        false
    }

    /// Stops the search, also the threads that wait in `may_begin`.
    fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        // A thread that saw `cancel` unset holds the lock until it waits, so
        // after this it hears the call. A poisoned lock will do.
        drop(self.out.lock());
        self.moved.notify_all();
    }
}

/// A running search. Dropping it stops it.
pub struct Search {
    shared: Arc<Shared>,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.shared.stop();
    }
}

impl Search {
    /// Searches the files under `root` for `query` after a short wait, on
    /// background threads: those of `files`, the finder's listing. `wake`
    /// is called when results
    /// wait for `take`, and once more when the search is done. Fails at
    /// once when the query is not a valid pattern.
    pub fn start(
        root: PathBuf,
        query: &str,
        opts: Options,
        files: Arc<Index>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Search, String> {
        let matcher = matcher(query, opts)?;
        let shared = Arc::new(Shared::default());
        let search = Search { shared: shared.clone() };
        let wake_now = wake.clone();
        let spawned = std::thread::Builder::new().name("nyx-search".into()).spawn(move || {
            let start = Instant::now();
            while start.elapsed() < DEBOUNCE {
                if shared.cancel.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            run(&root, &matcher, &files, &shared, &wake);
            shared.done.store(true, Ordering::Release);
            shared.woken.store(true, Ordering::Release);
            wake();
        });
        if spawned.is_err() {
            // Nothing will be searched: say so, or "searching…" stays.
            search.shared.done.store(true, Ordering::Release);
            search.shared.woken.store(true, Ordering::Release);
            wake_now();
        }
        Ok(search)
    }

    /// Moves the lines found since the last call to the end of `out`;
    /// true when there were any.
    pub fn take(&self, out: &mut Vec<Line>) -> bool {
        self.shared.woken.store(false, Ordering::Release);
        let mut o = self.shared.out.lock().unwrap();
        let any = !o.ready.is_empty();
        out.append(&mut o.ready);
        any
    }

    /// The search has ended; lines may still wait for `take`.
    pub fn done(&self) -> bool {
        self.shared.done.load(Ordering::Acquire)
    }

    /// It stopped at `MAX_MATCHES`.
    pub fn capped(&self) -> bool {
        self.shared.out.lock().unwrap().capped
    }

    /// Files with matches handed over so far.
    pub fn files(&self) -> usize {
        self.shared.out.lock().unwrap().files
    }
}

/// The files to search, sorted.
fn file_list(files: &Index) -> Vec<String> {
    let mut list: Vec<String> = (0..files.len()).map(|i| files.path(i).to_string()).collect();
    list.sort_unstable();
    list
}

fn run(root: &Path, matcher: &RegexMatcher, files: &Index, shared: &Arc<Shared>, wake: &Arc<dyn Fn() + Send + Sync>) {
    let list = file_list(files);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 12);
    in_order(shared, wake, list.len(), threads, WINDOW, |searcher, i| search_file(searcher, matcher, root, &list[i], &shared.cancel));
}

/// Stops the search when a thread panics: its file is never handed over, and
/// the others would wait for that for ever.
struct StopOnPanic<'a>(&'a Shared);

impl Drop for StopOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.stop();
        }
    }
}

/// Runs `search` on the files `0..count`, on `threads` threads and at most
/// `window` files ahead, and hands their lines over in order.
fn in_order(
    shared: &Shared,
    wake: &Arc<dyn Fn() + Send + Sync>,
    count: usize,
    threads: usize,
    window: usize,
    search: impl Fn(&mut Searcher, usize) -> Vec<Line> + Sync,
) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let _stop = StopOnPanic(shared);
                let mut searcher = SearcherBuilder::new()
                    .binary_detection(BinaryDetection::quit(0))
                    .line_number(true)
                    .build();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= count || !shared.may_begin(i, window) {
                        return;
                    }
                    let lines = search(&mut searcher, i);
                    hand_over(shared, wake, i, lines);
                }
            });
        }
    });
}

/// Whether `m` is of a file searched: a regular one, not too large.
fn searchable(m: &std::fs::Metadata) -> bool {
    m.is_file() && m.len() <= MAX_FILE_BYTES
}

/// The matching lines of one file; none when it is not a regular file, is
/// binary, too large or cannot be read.
fn search_file(searcher: &mut Searcher, matcher: &RegexMatcher, root: &Path, rel: &str, cancel: &AtomicBool) -> Vec<Line> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = root.join(rel);
    // Opening a FIFO or a terminal (or a link to one) can block: look at
    // what it is first, and open without waiting in case it changed since.
    if !std::fs::metadata(&path).is_ok_and(|m| searchable(&m)) {
        return Vec::new();
    }
    let Ok(file) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&path) else {
        return Vec::new();
    };
    if !file.metadata().is_ok_and(|m| searchable(&m)) {
        return Vec::new();
    }
    let mut sink = Collect { matcher, file: rel.into(), lines: Vec::new(), binary: false, cancel };
    if searcher.search_file(matcher, &file, &mut sink).is_err() || sink.binary {
        return Vec::new();
    }
    sink.lines
}

/// Results of file `i`: handed over with those of the files after it that
/// are done, once every file before it is.
fn hand_over(shared: &Shared, wake: &Arc<dyn Fn() + Send + Sync>, i: usize, lines: Vec<Line>) {
    let mut o = shared.out.lock().unwrap();
    if o.capped {
        return;
    }
    o.waiting += lines.len();
    o.early.insert(i, lines);
    let (from, before) = (o.next, o.lines);
    while let Some(lines) = {
        let next = o.next;
        o.early.remove(&next)
    } {
        o.next += 1;
        o.waiting -= lines.len();
        if lines.is_empty() {
            continue;
        }
        let room = MAX_MATCHES - o.lines;
        o.files += 1;
        let take = lines.len().min(room);
        o.lines += take;
        o.ready.extend(lines.into_iter().take(take));
        if o.lines >= MAX_MATCHES {
            o.capped = true;
            o.early.clear();
            o.waiting = 0;
            shared.cancel.store(true, Ordering::Relaxed);
            break;
        }
    }
    let grew = o.lines > before;
    let call = o.next > from && o.blocked > 0;
    drop(o);
    if call {
        shared.moved.notify_all();
    }
    if grew && !shared.woken.swap(true, Ordering::AcqRel) {
        wake();
    }
}

/// Collects the matching lines of a file.
struct Collect<'a> {
    matcher: &'a RegexMatcher,
    file: Arc<str>,
    lines: Vec<Line>,
    binary: bool,
    cancel: &'a AtomicBool,
}

impl Sink for Collect<'_> {
    type Error = std::io::Error;

    fn matched(&mut self, _: &Searcher, mat: &SinkMatch<'_>) -> Result<bool, std::io::Error> {
        if self.cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let mut line = mat.bytes();
        while let [rest @ .., b'\n' | b'\r'] = line {
            line = rest;
        }
        let mut hits = Vec::new();
        let _ = self.matcher.find_iter(line, |m| {
            if m.start() < m.end() {
                hits.push(m.start()..m.end());
            }
            hits.len() < MAX_HITS
        });
        let first = hits.first().map_or(0, |h| h.start);
        let (text, hits) = shown(line, &hits);
        self.lines.push(Line {
            file: self.file.clone(),
            line: mat.line_number().unwrap_or(0) as usize,
            col: String::from_utf8_lossy(&line[..first]).chars().count() + 1,
            text,
            hits,
        });
        Ok(self.lines.len() < MAX_MATCHES)
    }

    fn binary_data(&mut self, _: &Searcher, _: u64) -> Result<bool, std::io::Error> {
        self.binary = true;
        Ok(false)
    }
}

/// Whether byte `b` continues a UTF-8 character.
fn inside(b: u8) -> bool {
    (0x80..0xC0).contains(&b)
}

/// `line` as shown, and `hits` (sorted byte ranges of it) in that text:
/// without its indentation, cut to `SHOWN` bytes around the first hit,
/// with `…` where cut, bytes that are not UTF-8 replaced and control
/// characters (tabs) as spaces.
pub fn shown(line: &[u8], hits: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let first = hits.first().map_or(0, |h| h.start);
    let indent = line.iter().take_while(|b| matches!(b, b' ' | b'\t')).count().min(first);
    let mut start = indent;
    let mut end = line.len();
    if end - start > SHOWN {
        start = start.max(first.saturating_sub(BEFORE));
        while start < line.len() && inside(line[start]) {
            start += 1;
        }
        end = (start + SHOWN).min(line.len());
        while end < line.len() && end > start && inside(line[end]) {
            end -= 1;
        }
    }
    let mut text = String::with_capacity(end - start + 8);
    let mut out = Vec::new();
    if start > indent {
        text.push('…');
    }
    let mut at = start;
    for h in hits {
        let (s, e) = (h.start.clamp(start, end), h.end.clamp(start, end));
        if s >= e || s < at {
            continue;
        }
        text.push_str(&String::from_utf8_lossy(&line[at..s]));
        let from = text.len();
        text.push_str(&String::from_utf8_lossy(&line[s..e]));
        out.push(from..text.len());
        at = e;
    }
    text.push_str(&String::from_utf8_lossy(&line[at..end]));
    if end < line.len() {
        text.push('…');
    }
    // Same length in bytes: the ranges stay right.
    let text = text.chars().map(|c| if c.is_ascii_control() { ' ' } else { c }).collect();
    (text, out)
}

#[cfg(test)]
mod window_tests;

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use std::os::unix::fs::OpenOptionsExt;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-search-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, path: &str, text: impl AsRef<[u8]>) {
        let p = dir.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// The finder's listing of `dir`.
    fn listing(dir: &Path) -> Arc<Index> {
        let scan = crate::finder::Scan::start(dir.to_path_buf(), Vec::new(), || {});
        let deadline = Instant::now() + Duration::from_secs(20);
        while !scan.done() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(scan.done());
        let mut index = Index::default();
        scan.take(&mut index);
        Arc::new(index)
    }

    /// Runs a search to the end, in `files` or else the listing of `dir`;
    /// the lines and whether it was capped. The lines are checked to arrive
    /// in order on the way.
    fn search_in(dir: &Path, query: &str, opts: Options, files: Option<Arc<Index>>) -> Result<(Vec<Line>, bool), String> {
        let files = files.unwrap_or_else(|| listing(dir));
        let s = Search::start(dir.to_path_buf(), query, opts, files, Arc::new(|| {}))?;
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut out = Vec::new();
        while !s.done() && Instant::now() < deadline {
            let before = out.len();
            s.take(&mut out);
            // What was shown stays where it was.
            assert!(out[..before].iter().zip(&out).all(|(a, b)| a == b));
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(s.done());
        s.take(&mut out);
        let key = |l: &Line| (l.file.to_string(), l.line);
        assert!(out.windows(2).all(|w| key(&w[0]) < key(&w[1])), "out of order");
        Ok((out, s.capped()))
    }

    fn found(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| format!("{}:{}", l.file, l.line)).collect()
    }

    fn tree() -> PathBuf {
        let dir = temp_dir("tree");
        write(&dir, ".gitignore", "target/\n");
        write(&dir, "src/main.rs", "fn main() {\n    let needle = 1;\n    Needle::new();\n}\n");
        write(&dir, "src/lib.rs", "// needles and pins\npub fn haystack() {}\n");
        write(&dir, "target/out.rs", "needle\n");
        write(&dir, "bin.dat", b"needle\0\x01\x02 needle\n");
        write(&dir, "README.md", "A needle in a haystack.\n");
        dir
    }

    #[test]
    fn literal_smart_case_word_and_regex() {
        let dir = tree();
        let o = Options::default();
        let (l, capped) = search_in(&dir, "needle", o, None).unwrap();
        // .gitignore and the binary file are skipped.
        assert_eq!(found(&l), ["README.md:1", "src/lib.rs:1", "src/main.rs:2", "src/main.rs:3"]);
        assert!(!capped);
        assert_eq!(l[2].text, "let needle = 1;");
        assert_eq!(l[2].hits, [4..10]);
        assert_eq!(l[2].col, 9);
        // An uppercase letter turns case on.
        let (l, _) = search_in(&dir, "Needle", o, None).unwrap();
        assert_eq!(found(&l), ["src/main.rs:3"]);
        // Match case.
        let (l, _) = search_in(&dir, "needle", Options { case: true, ..o }, None).unwrap();
        assert_eq!(found(&l), ["README.md:1", "src/lib.rs:1", "src/main.rs:2"]);
        // Whole words: not "needles".
        let (l, _) = search_in(&dir, "needle", Options { word: true, ..o }, None).unwrap();
        assert_eq!(found(&l), ["README.md:1", "src/main.rs:2", "src/main.rs:3"]);
        // Literal text: the dot is a dot.
        let (l, _) = search_in(&dir, "stack.", o, None).unwrap();
        assert_eq!(found(&l), ["README.md:1"]);
        let (l, _) = search_in(&dir, "n.edle", o, None).unwrap();
        assert!(l.is_empty());
        let (l, _) = search_in(&dir, "n.edle", Options { regex: true, ..o }, None).unwrap();
        assert_eq!(l.len(), 4);
        let (l, _) = search_in(&dir, r"fn \w+\(\)", Options { regex: true, ..o }, None).unwrap();
        assert_eq!(found(&l), ["src/lib.rs:2", "src/main.rs:1"]);
        assert_eq!(l[0].hits, [4..17]);
        // Searching a complete listing finds the same.
        let mut index = Index::default();
        for p in ["src/main.rs", "README.md", "src/lib.rs", "gone.rs"] {
            index.push(p);
        }
        let (l, _) = search_in(&dir, "needle", o, Some(Arc::new(index))).unwrap();
        assert_eq!(found(&l), ["README.md:1", "src/lib.rs:1", "src/main.rs:2", "src/main.rs:3"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_regex_is_an_error() {
        let dir = temp_dir("bad");
        for q in ["(", "[a-", "a{99999999}", "\\"] {
            let err = Search::start(dir.clone(), q, Options { regex: true, ..Default::default() }, listing(&dir), Arc::new(|| {}));
            let err = err.err().expect(q);
            assert!(!err.is_empty() && !err.contains('\n'), "{err}");
        }
        // Literal text has no syntax to get wrong.
        for q in ["(", "[a-", "\\", "$(x)", "a{99999999}"] {
            assert!(search_in(&dir, q, Options::default(), None).is_ok(), "{q}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stops_at_the_cap() {
        let dir = temp_dir("cap");
        let body = "hit\n".repeat(1500);
        for i in 0..5 {
            write(&dir, &format!("f{i}.txt"), &body);
        }
        let (l, capped) = search_in(&dir, "hit", Options::default(), None).unwrap();
        assert!(capped);
        assert_eq!(l.len(), MAX_MATCHES);
        assert_eq!(found(&l[..2]), ["f0.txt:1", "f0.txt:2"]);
        assert_eq!(found(&l[MAX_MATCHES - 1..]), ["f3.txt:500"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelling_stops_quickly() {
        let dir = temp_dir("cancel");
        let body = "some text that does not match\n".repeat(20_000);
        for i in 0..200 {
            write(&dir, &format!("d{}/f{i}.txt", i % 10), &body);
        }
        let s = Search::start(dir.clone(), "zzzz", Options::default(), listing(&dir), Arc::new(|| {})).unwrap();
        // Before the wait is over: nothing is searched at all.
        drop(s);
        let s = Search::start(dir.clone(), "zzzz", Options::default(), listing(&dir), Arc::new(|| {})).unwrap();
        let shared = s.shared.clone();
        std::thread::sleep(DEBOUNCE + Duration::from_millis(10));
        let t = Instant::now();
        drop(s);
        while !shared.done.load(Ordering::Acquire) && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn long_lines_are_cut_around_the_match() {
        let mut line = "x".repeat(5000).into_bytes();
        line.extend_from_slice(b"NEEDLE");
        line.extend("é".repeat(400).bytes());
        let at = 5000;
        let (text, hits) = shown(&line, &[at..at + 6]);
        assert!(text.starts_with('…') && text.ends_with('…'), "{text}");
        assert!(text.len() <= SHOWN + 6);
        assert_eq!(&text[hits[0].clone()], "NEEDLE");
        // Indentation goes, tabs show as spaces.
        let (text, hits) = shown(b"\t\t  let\tx = 1;", &[4..7]);
        assert_eq!(text, "let x = 1;");
        assert_eq!(hits, [0..3]);
        // Short lines are whole.
        let (text, hits) = shown(b"a b c", &[2..3]);
        assert_eq!((text.as_str(), hits), ("a b c", vec![2..3]));
    }

    #[test]
    fn lines_that_are_not_utf8() {
        let dir = temp_dir("latin1");
        write(&dir, "latin1.txt", b"caf\xe9 needle \xff end\n");
        let (l, _) = search_in(&dir, "needle", Options::default(), None).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(&l[0].text[l[0].hits[0].clone()], "needle");
        assert!(l[0].text.starts_with("caf\u{FFFD} "));
        assert_eq!(l[0].col, 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn large_files_are_skipped() {
        let dir = temp_dir("large");
        let mut big = vec![b'a'; MAX_FILE_BYTES as usize + 1];
        big[..7].copy_from_slice(b"needle\n");
        write(&dir, "big.txt", &big);
        write(&dir, "small.txt", "needle\n");
        let (l, _) = search_in(&dir, "needle", Options::default(), None).unwrap();
        assert_eq!(found(&l), ["small.txt:1"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Runs a search, in `files` or else the listing of `dir`; None when it
    /// did not end within `secs`.
    fn run_for(dir: &Path, query: &str, opts: Options, files: Option<Arc<Index>>, secs: u64) -> Option<Vec<Line>> {
        let files = files.unwrap_or_else(|| listing(dir));
        let s = Search::start(dir.to_path_buf(), query, opts, files, Arc::new(|| {})).ok()?;
        let deadline = Instant::now() + Duration::from_secs(secs);
        let mut out = Vec::new();
        while !s.done() && Instant::now() < deadline {
            s.take(&mut out);
            std::thread::sleep(Duration::from_millis(2));
        }
        let done = s.done();
        s.take(&mut out);
        done.then_some(out)
    }

    #[test]
    fn fifos_and_devices_are_skipped_not_opened() {
        let dir = temp_dir("fifo");
        write(&dir, "a.txt", "needle\n");
        write(&dir, "c.txt", "needle\n");
        let fifo = dir.join("b.fifo");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        std::os::unix::fs::symlink(&fifo, dir.join("b2.link")).unwrap();
        std::os::unix::fs::symlink("/dev/tty", dir.join("b3.tty")).unwrap();
        let walked = run_for(&dir, "needle", Options::default(), None, 5);
        let mut index = Index::default();
        for p in ["a.txt", "b.fifo", "b2.link", "b3.tty", "c.txt"] {
            index.push(p);
        }
        let listed = run_for(&dir, "needle", Options::default(), Some(Arc::new(index)), 5);
        // Lets a thread stuck opening the FIFO end, should there be one.
        let _w = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(&fifo);
        let _ = std::fs::remove_dir_all(&dir);
        for got in [walked, listed] {
            let got = got.expect("the search ended");
            let files: Vec<&str> = got.iter().map(|l| &*l.file).collect();
            assert_eq!(files, ["a.txt", "c.txt"]);
        }
    }

    #[test]
    fn column_after_a_byte_order_mark_is_the_editors() {
        // The editor drops the mark; the column counts from after it.
        let dir = temp_dir("bom");
        write(&dir, "bom.txt", "\u{FEFF}needle here\n");
        let got = run_for(&dir, "needle", Options::default(), None, 10).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].col, 1);
    }

    /// `shown` on random lines and hits: ranges inside the text, on char
    /// boundaries, in order, and the text not much longer than `SHOWN`.
    #[test]
    fn shown_keeps_hits_on_char_boundaries() {
        let mut seed: u64 = 0x1234_5678_9abc_def0;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let pieces: [&[u8]; 12] = [
            b"a",
            b"needle",
            b" ",
            b"\t",
            "é".as_bytes(),
            "😀".as_bytes(),
            "e\u{301}".as_bytes(),
            "漢".as_bytes(),
            b"\xff",
            b"\x80\x80",
            b"\r",
            b"\x01",
        ];
        let patterns = ["needle", "a", "é", "😀", "\\s+", "(?-u:\\xff)"];
        for _ in 0..20_000 {
            let mut line = Vec::new();
            for _ in 0..rnd(400) {
                line.extend_from_slice(pieces[rnd(pieces.len())]);
            }
            let m = matcher(patterns[rnd(patterns.len())], Options { regex: true, ..Default::default() }).unwrap();
            let mut hits = Vec::new();
            let _ = m.find_iter(&line, |x| {
                if x.start() < x.end() {
                    hits.push(x.start()..x.end());
                }
                hits.len() < MAX_HITS
            });
            let (text, out) = shown(&line, &hits);
            for r in &out {
                assert!(r.start < r.end && r.end <= text.len(), "{r:?} in {text:?}");
                assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end), "{r:?} in {text:?}");
            }
            assert!(out.windows(2).all(|w| w[0].end <= w[1].start));
            assert!(text.chars().count() <= SHOWN + 2, "chars {}", text.chars().count());
        }
    }

    /// The same lines as ripgrep on a tree with ignore files, odd names and
    /// encodings; skipped when `rg` is not installed.
    #[test]
    fn same_lines_as_ripgrep() {
        use std::process::Command;
        if Command::new("rg").arg("--version").output().is_err() {
            return;
        }
        let dir = temp_dir("oracle");
        write(&dir, ".gitignore", "ignored/\n*.log\n!keep.log\n");
        write(&dir, "sub/.ignore", "secret.txt\n");
        write(&dir, "sub/.gitignore", "*.tmp\n");
        write(&dir, "sub/secret.txt", "needle secret\n");
        write(&dir, "sub/x.tmp", "needle tmp\n");
        write(&dir, "sub/deep/a.rs", "fn needle() {}\nlet Needle = 1;\nNEEDLE\nneedles\n_needle_\nneedle1\nnéedle\nÉcole école\n");
        write(&dir, "ignored/b.txt", "needle\n");
        write(&dir, "a.log", "needle\n");
        write(&dir, "keep.log", "needle log\n");
        write(&dir, ".hidden/h.txt", "needle hidden\n");
        write(&dir, ".git/config", "needle git\n");
        write(&dir, "crlf.txt", "needle\r\nfoo needle\r\nbar\r\n");
        write(&dir, "cr.txt", "needle\rneedle\rx\n");
        write(&dir, "nofinal.txt", "a\nneedle");
        write(&dir, "empty.txt", "");
        write(&dir, "long.txt", format!("{}needle{}\n", "x".repeat(100_000), "y".repeat(50_000)));
        write(&dir, "latin1.txt", b"caf\xe9 needle\n\xff\xfe\n");
        write(&dir, "utf16.txt", b"\xff\xfen\x00e\x00e\x00d\x00l\x00e\x00\n\x00");
        write(&dir, "bin.dat", b"needle\0\n");
        write(&dir, "-dash.txt", "needle dash\n");
        write(&dir, "sp ace.txt", "needle space\n");
        write(&dir, "uni/ü.txt", "needle ü\n");
        write(&dir, "meta.txt", "a.b a+b (x) [y] $z ^w \\ needle.*\n");
        let regex = Options { regex: true, ..Default::default() };
        let queries: &[(&str, Options)] = &[
            ("needle", Options::default()),
            ("Needle", Options::default()),
            ("needle", Options { case: true, ..Default::default() }),
            ("needle", Options { word: true, ..Default::default() }),
            ("école", Options::default()),
            ("École", Options::default()),
            ("a.b", Options::default()),
            ("(x)", Options::default()),
            ("needle.*", Options::default()),
            ("^needle$", regex),
            ("^", regex),
            ("e*", regex),
            ("needle|secret", regex),
            (r"\bneedle\b", regex),
            ("needle", Options { word: true, ..regex }),
            ("ne", Options { word: true, ..Default::default() }),
        ];
        for (q, o) in queries {
            let ours = run_for(&dir, q, *o, None, 20).unwrap();
            let mut ours: Vec<String> = ours.iter().map(|l| format!("{}:{}", l.file, l.line)).collect();
            ours.sort();
            let mut rg = Command::new("rg");
            rg.current_dir(&dir).args(["--no-config", "--line-number", "--no-heading", "--with-filename", "--hidden"]);
            rg.args(["-g", "!.git", "--color", "never", "--no-messages"]);
            rg.arg(if o.case { "--case-sensitive" } else { "--smart-case" });
            if o.word {
                rg.arg("-w");
            }
            if !o.regex {
                rg.arg("-F");
            }
            rg.arg("-e").arg(q).arg("--").arg(".");
            let out = rg.output().unwrap();
            let mut theirs: Vec<String> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| {
                    let l = l.strip_prefix("./").unwrap_or(l);
                    let mut it = l.splitn(3, ':');
                    Some(format!("{}:{}", it.next()?, it.next()?))
                })
                .collect();
            theirs.sort();
            theirs.dedup();
            assert_eq!(ours, theirs, "query {q:?} {o:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 200 keystrokes a few milliseconds apart, each starting a search and
    /// dropping the last: the threads of each end soon after.
    #[test]
    fn fast_typing_does_not_pile_up_threads() {
        let dir = temp_dir("rapid");
        for i in 0..300 {
            write(&dir, &format!("d{}/f{i}.txt", i % 10), "some text needle\n".repeat(200));
        }
        let mut started = Vec::new();
        let mut s = None;
        let files = listing(&dir);
        for k in 0..200 {
            let next = Search::start(dir.clone(), &format!("needle{}", k % 7), Options::default(), files.clone(), Arc::new(|| {})).unwrap();
            started.push(next.shared.clone());
            s = Some(next);
            std::thread::sleep(Duration::from_millis(if k % 20 == 0 { 60 } else { 5 }));
        }
        drop(s);
        // A search's thread holds its share until it ends.
        let deadline = Instant::now() + Duration::from_secs(5);
        while started.iter().any(|x| Arc::strong_count(x) > 1) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        let left = started.iter().filter(|x| Arc::strong_count(x) > 1).count();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(left, 0, "{left} searches still running");
    }

    /// Times to the first lines and to the end, without the wait before
    /// searching, in the directories of `NYX_SEARCH_DIRS` (`:` between
    /// them) for `NYX_SEARCH_QUERY`. Run with `cargo test --release
    /// search_speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn search_speed() {
        let dirs = std::env::var("NYX_SEARCH_DIRS").unwrap_or_else(|_| ".".into());
        let query = std::env::var("NYX_SEARCH_QUERY").unwrap_or_else(|_| "fn main".into());
        for dir in dirs.split(':') {
            {
                let t = Instant::now();
                let files = listing(Path::new(dir));
                let listed = t.elapsed();
                let first = Arc::new(Mutex::new(None::<Instant>));
                let wake = {
                    let first = first.clone();
                    Arc::new(move || {
                        first.lock().unwrap().get_or_insert_with(Instant::now);
                    })
                };
                let start = Instant::now();
                let s = Search::start(dir.into(), &query, Options::default(), files, wake).unwrap();
                while !s.done() {
                    std::thread::sleep(Duration::from_micros(200));
                }
                let end = start.elapsed();
                let mut out = Vec::new();
                s.take(&mut out);
                let first = first.lock().unwrap().map(|t| t - start).unwrap_or(end);
                let ms = |d: Duration| (d.saturating_sub(DEBOUNCE)).as_secs_f64() * 1000.0;
                println!(
                    "{dir} (listed in {:.1} ms): {} lines in {} files{}, first {:.1} ms, done {:.1} ms",
                    listed.as_secs_f64() * 1000.0,
                    out.len(),
                    s.files(),
                    if s.capped() { " (capped)" } else { "" },
                    ms(first),
                    ms(end)
                );
            }
        }
    }
}
