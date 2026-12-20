//! File paths in terminal output, opened with ⌘-click: finding one under
//! the pointer, with the line and column that compilers, grep, tracebacks
//! and stack frames print with it; resolving it against the pane's
//! directory; and learning whether it exists without holding up the
//! window (a stat on a network volume can take long).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A path as written in the text, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// The path, unquoted and unescaped.
    pub path: String,
    pub line: Option<usize>,
    pub col: Option<usize>,
    /// The characters to underline: the path and its line and column.
    pub range: Range<usize>,
}

/// Longest path considered, in characters.
const MAX_LEN: usize = 1024;

/// Characters that end an unquoted path.
fn is_delim(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c, '"' | '\'' | '`' | '(' | ')' | '[' | ']' | '<' | '>' | '{' | '}' | '|' | '\0')
}

fn digits(text: &[char]) -> Option<usize> {
    if text.is_empty() || text.len() > 9 || !text.iter().all(char::is_ascii_digit) {
        return None;
    }
    text.iter().collect::<String>().parse().ok()
}

/// `:LINE[:COL]` or `(LINE[,COL])` at the start of `text`: the line, the
/// column, and how many characters they take.
fn location(text: &[char]) -> Option<(usize, Option<usize>, usize)> {
    let number = |from: usize| -> Option<(usize, usize)> {
        let len = text[from.min(text.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
        Some((digits(&text[from..from + len])?, from + len))
    };
    match text.first()? {
        ':' => {
            let (line, end) = number(1)?;
            if text.get(end) == Some(&':')
                && let Some((col, end)) = number(end + 1)
            {
                return Some((line, Some(col), end));
            }
            Some((line, None, end))
        }
        '(' => {
            let (line, end) = number(1)?;
            match text.get(end) {
                Some(')') => Some((line, None, end + 1)),
                Some(',') => {
                    let start = end + 1 + usize::from(text.get(end + 1) == Some(&' '));
                    let (col, end) = number(start)?;
                    (text.get(end) == Some(&')')).then_some((line, Some(col), end + 1))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// `, line N` after a quoted path (Python tracebacks).
fn python_line(text: &[char]) -> Option<usize> {
    let rest = text.strip_prefix(&[',', ' ', 'l', 'i', 'n', 'e', ' '][..])?;
    let len = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    digits(&rest[..len])
}

/// Paths that may be under character `at` of `text` (a logical line), the
/// likeliest first; the first that exists is the one meant.
pub fn candidates(text: &[char], at: usize) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    if at >= text.len() {
        return out;
    }
    let mut push = |c: Candidate| {
        if plausible(&c.path) && !out.iter().any(|o| o.path == c.path && o.line == c.line && o.col == c.col) {
            out.push(c);
        }
    };
    // Inside quotes: the quoted text, spaces and all.
    if let Some((open, close)) = quoted(text, at) {
        let path: String = text[open + 1..close].iter().collect();
        let after = &text[close + 1..];
        let mut c = Candidate { path, line: None, col: None, range: open + 1..close };
        if let Some(line) = python_line(after) {
            c.line = Some(line);
        } else if let Some((line, col, _)) = location(after) {
            c.line = Some(line);
            c.col = col;
        }
        if c.path.trim() == c.path {
            push(c);
        }
    }
    for c in unquoted(text, at) {
        push(c);
    }
    out
}

/// The quotes around `at` (either inclusive), pairing each quote with the
/// next of its kind from the start of the line.
fn quoted(text: &[char], at: usize) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for q in ['"', '\'', '`'] {
        let mut open: Option<usize> = None;
        for (i, &c) in text.iter().enumerate() {
            if c != q || (i > 0 && text[i - 1] == '\\') {
                continue;
            }
            match open.take() {
                None => open = Some(i),
                Some(o) => {
                    if o <= at && at <= i && i > o + 1 && best.is_none_or(|(bo, _)| o > bo) {
                        best = Some((o, i));
                    }
                }
            }
        }
    }
    best
}

/// The unquoted word around `at`, read as a path: trailing punctuation
/// trimmed, a backslash escaping the next character, a line and column
/// after it split off; then, for `a/` and `b/` of git diffs, without them.
fn unquoted(text: &[char], at: usize) -> Vec<Candidate> {
    let escaped = |i: usize| i > 0 && text[i - 1] == '\\';
    let part = |i: usize| !is_delim(text[i]) || escaped(i);
    if !part(at) {
        return Vec::new();
    }
    let mut start = at;
    while start > 0 && part(start - 1) {
        start -= 1;
    }
    let mut end = at + 1;
    while end < text.len() && (part(end) || text[end] == '\\' && end + 1 < text.len()) {
        end += if text[end] == '\\' { 2 } else { 1 };
    }
    // On the `12,5` of `path(12,5)`: the path before it.
    if text[start..end].iter().all(|c| c.is_ascii_digit() || *c == ',')
        && start >= 2
        && text[start - 1] == '('
        && part(start - 2)
    {
        return unquoted(text, start - 2);
    }
    if end - start > MAX_LEN {
        return Vec::new();
    }
    // Trailing punctuation belongs to the prose, but `..` and `x/.` keep
    // their dots.
    let mut stop = end;
    while stop > start + 1 && !escaped(stop - 1) {
        let c = text[stop - 1];
        let drop = match c {
            ',' | ';' | ':' | '!' | '?' => true,
            '.' => !matches!(text[stop - 2], '.' | '/'),
            _ => false,
        };
        if !drop {
            break;
        }
        stop -= 1;
    }
    let word = &text[start..stop];
    let mut out = Vec::new();
    // A line and column after it: `path:12:5`, or `path(12,5)` just after.
    let mut colon = None;
    for (i, &c) in word.iter().enumerate().rev() {
        if c == ':' && i > 0 && !escaped(start + i) && location(&word[i..]).is_some_and(|(_, _, len)| i + len == word.len()) {
            colon = Some(i);
        }
    }
    if let Some(i) = colon {
        let (line, col, _) = location(&word[i..]).unwrap_or((0, None, 0));
        // A name that really has the colon comes first.
        out.push(Candidate { path: unescape(word), line: None, col: None, range: start..stop });
        out.push(Candidate { path: unescape(&word[..i]), line: Some(line), col, range: start..stop });
    } else if stop == end
        && let Some((line, col, len)) = location(&text[end..])
        && text[end] == '('
    {
        out.push(Candidate { path: unescape(word), line: Some(line), col, range: start..end + len });
    } else {
        out.push(Candidate { path: unescape(word), line: None, col: None, range: start..stop });
    }
    // `a/x` and `b/x` of `git diff`: tried as `x` when not there as they are.
    let stripped: Vec<Candidate> = out
        .iter()
        .filter_map(|c| {
            let rest = c.path.strip_prefix("a/").or_else(|| c.path.strip_prefix("b/"))?;
            Some(Candidate { path: rest.to_string(), ..c.clone() })
        })
        .collect();
    out.extend(stripped);
    out
}

fn unescape(text: &[char]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.iter();
    while let Some(&c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out
}

/// Worth asking the file system about: not empty, not a URL, not only
/// digits and punctuation.
fn plausible(path: &str) -> bool {
    !path.is_empty()
        && path.chars().count() <= MAX_LEN
        && !path.contains("://")
        && !path.contains('\0')
        && path.chars().any(|c| c.is_alphanumeric() || matches!(c, '.' | '/' | '~'))
        && !path.chars().all(|c| c.is_ascii_digit() || c.is_ascii_punctuation() && c != '.' && c != '/' && c != '~')
}

/// `path` as a place on disk: `~` is the home directory, a relative path
/// is in `cwd`.
pub fn resolve(path: &str, cwd: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    if path == "~" {
        return home.map(Path::to_path_buf);
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home.map(|h| h.join(rest));
    }
    if path.starts_with('~') {
        return None;
    }
    let p = Path::new(path);
    if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        cwd.map(|d| d.join(p))
    }
}

/// What is at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File,
    Dir,
    Missing,
}

/// A path found to exist, to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub dir: bool,
    pub line: Option<usize>,
    pub col: Option<usize>,
    /// The characters to underline.
    pub range: Range<usize>,
}

/// How many lookups may wait on the file system at once; more are put
/// off until one returns.
const MAX_BUSY: usize = 4;

/// Results of lookups for one line of text in one directory.
#[derive(Default)]
struct Known {
    generation: u64,
    kinds: HashMap<PathBuf, Kind>,
}

/// Whether paths exist, asked on threads of their own: the answer for a
/// line under the pointer comes back as `wake` is called, and is kept
/// while the pointer stays on that line (with the same directory), so
/// moving over it asks nothing more.
pub struct Prober {
    key: Option<(Vec<char>, Option<PathBuf>)>,
    generation: u64,
    known: Arc<Mutex<Known>>,
    asked: HashSet<PathBuf>,
    busy: Arc<AtomicUsize>,
    wake: Arc<dyn Fn() + Send + Sync>,
    home: Option<PathBuf>,
}

impl Prober {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Prober {
            key: None,
            generation: 0,
            known: Arc::default(),
            asked: HashSet::new(),
            busy: Arc::default(),
            wake: Arc::new(wake),
            home: dirs::home_dir(),
        }
    }

    /// Forget what was learnt (⌘ was let go).
    pub fn forget(&mut self) {
        if self.key.is_some() {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.key = None;
        self.asked.clear();
        self.generation += 1;
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        known.generation = self.generation;
        known.kinds.clear();
    }

    /// The path under character `at` of `text`, a line of a pane in `cwd`,
    /// if it is known to exist. `None` too while that is not known yet:
    /// it is asked, and `wake` called once the answer is in.
    pub fn find(&mut self, text: &[char], at: usize, cwd: Option<&Path>) -> Option<Target> {
        if self.key.as_ref().is_none_or(|(t, d)| t != text || d.as_deref() != cwd) {
            self.reset();
            self.key = Some((text.to_vec(), cwd.map(Path::to_path_buf)));
        }
        let mut ask = Vec::new();
        let mut found = None;
        // A likelier candidate not known yet comes first: wait for it.
        let mut waiting = false;
        {
            let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            for c in candidates(text, at) {
                let Some(path) = resolve(&c.path, cwd, self.home.as_deref()) else {
                    continue;
                };
                match known.kinds.get(&path) {
                    Some(Kind::Missing) => {}
                    Some(&kind) => {
                        if !waiting {
                            found = Some(Target { path, dir: kind == Kind::Dir, line: c.line, col: c.col, range: c.range });
                        }
                        break;
                    }
                    None => {
                        waiting = true;
                        if !self.asked.contains(&path) {
                            ask.push(path);
                        }
                    }
                }
            }
        }
        if !ask.is_empty() {
            self.ask(ask);
        }
        found
    }

    fn ask(&mut self, paths: Vec<PathBuf>) {
        if self.busy.fetch_add(1, Ordering::SeqCst) >= MAX_BUSY {
            self.busy.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        self.asked.extend(paths.iter().cloned());
        let (known, busy, wake, generation) = (self.known.clone(), self.busy.clone(), self.wake.clone(), self.generation);
        let spawned = std::thread::Builder::new().name("nyx-paths".into()).spawn(move || {
            for path in paths {
                let kind = match std::fs::metadata(&path) {
                    Ok(m) if m.is_dir() => Kind::Dir,
                    Ok(_) => Kind::File,
                    Err(_) => Kind::Missing,
                };
                let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
                if known.generation != generation {
                    break;
                }
                known.kinds.insert(path, kind);
            }
            busy.fetch_sub(1, Ordering::SeqCst);
            wake();
        });
        if spawned.is_err() {
            self.busy.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The existing file or directory named in the text at `point` of
/// `term` (a pane in `cwd`), as far as `prober` knows yet, and its first
/// and last cells. The logical line is read whole, so a path the terminal
/// wrapped onto the next row is found whole too.
pub fn link_at(
    prober: &mut Prober,
    term: &nyx_vt::Terminal,
    point: nyx_vt::Point,
    cwd: Option<&Path>,
) -> Option<(Target, nyx_vt::Point, nyx_vt::Point)> {
    let (chars, at) = term.line_chars(point)?;
    let text: Vec<char> = chars.iter().map(|c| c.0).collect();
    let target = prober.find(&text, at, cwd)?;
    let start = chars.get(target.range.start)?.1;
    let end = chars.get(target.range.end.checked_sub(1)?)?.1;
    Some((target, start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    /// The candidates under the first `^` of `mark`, drawn under `text`.
    fn at(text: &str, mark: &str) -> Vec<(String, Option<usize>, Option<usize>, String)> {
        let t = chars(text);
        let i = mark.chars().position(|c| c == '^').unwrap();
        candidates(&t, i)
            .into_iter()
            .map(|c| (c.path, c.line, c.col, t[c.range].iter().collect()))
            .collect()
    }

    fn one(path: &str, line: Option<usize>, col: Option<usize>, shown: &str) -> (String, Option<usize>, Option<usize>, String) {
        (path.into(), line, col, shown.into())
    }

    #[test]
    fn plain_paths() {
        assert_eq!(at("see src/main.rs now", "     ^"), [one("src/main.rs", None, None, "src/main.rs")]);
        assert_eq!(at("see src/main.rs now", "              ^"), [one("src/main.rs", None, None, "src/main.rs")]);
        assert_eq!(at("./x ../y ~/z /abs/p", "^"), [one("./x", None, None, "./x")]);
        assert_eq!(at("./x ../y ~/z /abs/p", "    ^"), [one("../y", None, None, "../y")]);
        assert_eq!(at("./x ../y ~/z /abs/p", "         ^"), [one("~/z", None, None, "~/z")]);
        assert_eq!(at("./x ../y ~/z /abs/p", "             ^"), [one("/abs/p", None, None, "/abs/p")]);
        assert_eq!(at("cd ..", "   ^"), [one("..", None, None, "..")]);
        assert_eq!(at("Makefile", "^"), [one("Makefile", None, None, "Makefile")]);
        assert_eq!(at("日本/ファイル.md", "^"), [one("日本/ファイル.md", None, None, "日本/ファイル.md")]);
        // Between words, and on words that cannot be paths.
        assert!(at("a  b", " ^").is_empty());
        assert!(at("--> 12", "^").is_empty());
        assert!(at("x 1234 y", "  ^").is_empty());
        assert!(at("https://example.com/a", "        ^").is_empty());
    }

    #[test]
    fn lines_and_columns() {
        // Compilers and grep -n, with the message after.
        assert_eq!(at("src/a.rs:12: x", "^"), [one("src/a.rs:12", None, None, "src/a.rs:12"), one("src/a.rs", Some(12), None, "src/a.rs:12")]);
        assert_eq!(at("src/a.rs:12:5: error", "      ^")[1], one("src/a.rs", Some(12), Some(5), "src/a.rs:12:5"));
        // rustc.
        assert_eq!(at("  --> src/main.rs:12:5", "      ^")[1], one("src/main.rs", Some(12), Some(5), "src/main.rs:12:5"));
        // On the numbers themselves.
        assert_eq!(at("a.rs:12:5", "      ^")[1], one("a.rs", Some(12), Some(5), "a.rs:12:5"));
        // MSVC and TypeScript.
        assert_eq!(at("src/a.ts(12,5): error TS1", "^"), [one("src/a.ts", Some(12), Some(5), "src/a.ts(12,5)")]);
        assert_eq!(at("a.c(7) : warning", "^"), [one("a.c", Some(7), None, "a.c(7)")]);
        assert_eq!(at("src/a.ts(12,5): error", "          ^"), [one("src/a.ts", Some(12), Some(5), "src/a.ts(12,5)")]);
        // Python.
        assert_eq!(
            at(r#"  File "/x/my app.py", line 12, in f"#, "         ^")[0],
            one("/x/my app.py", Some(12), None, "/x/my app.py")
        );
        // Node stack frames.
        assert_eq!(at("    at f (/x/a.js:3:9)", "          ^")[1], one("/x/a.js", Some(3), Some(9), "/x/a.js:3:9"));
        assert_eq!(at("    at /x/a.js:3:9", "       ^")[1], one("/x/a.js", Some(3), Some(9), "/x/a.js:3:9"));
    }

    #[test]
    fn wrapping_and_trailing_punctuation() {
        for (text, mark) in [
            ("(src/a.rs)", " ^"),
            ("[src/a.rs]", " ^"),
            ("<src/a.rs>", " ^"),
            ("'src/a.rs'", " ^"),
            ("\"src/a.rs\"", " ^"),
            ("`src/a.rs`", " ^"),
            ("see src/a.rs.", "    ^"),
            ("see src/a.rs,", "    ^"),
            ("see src/a.rs;", "    ^"),
            ("see src/a.rs:", "    ^"),
        ] {
            assert_eq!(at(text, mark), [one("src/a.rs", None, None, "src/a.rs")], "{text}");
        }
        // The dot of the name stays.
        assert_eq!(at("foo.rs", "^"), [one("foo.rs", None, None, "foo.rs")]);
        assert_eq!(at("in x/. now", "   ^"), [one("x/.", None, None, "x/.")]);
    }

    #[test]
    fn spaces_when_quoted_or_escaped() {
        // The word under the pointer is tried too, after.
        assert_eq!(
            at(r#"open "my file.txt" now"#, "         ^"),
            [one("my file.txt", None, None, "my file.txt"), one("file.txt", None, None, "file.txt")]
        );
        assert_eq!(at("open 'a b/c d.rs':3 x", "      ^")[0], one("a b/c d.rs", Some(3), None, "a b/c d.rs"));
        assert_eq!(at(r"ls my\ file.txt x", "      ^"), [one("my file.txt", None, None, r"my\ file.txt")]);
        assert_eq!(at(r"ls my\ file.txt x", "^").len(), 1);
        // An apostrophe in prose does not hide the word.
        assert_eq!(at("don't src/a.rs now", "      ^").last().unwrap(), &one("src/a.rs", None, None, "src/a.rs"));
    }

    #[test]
    fn git_diff_prefixes() {
        assert_eq!(
            at("--- a/src/main.rs", "    ^"),
            [one("a/src/main.rs", None, None, "a/src/main.rs"), one("src/main.rs", None, None, "a/src/main.rs")]
        );
        assert_eq!(
            at("diff --git a/x.rs b/x.rs", "                  ^"),
            [one("b/x.rs", None, None, "b/x.rs"), one("x.rs", None, None, "b/x.rs")]
        );
    }

    #[test]
    fn resolving() {
        let cwd = Path::new("/w");
        let home = Path::new("/Users/me");
        assert_eq!(resolve("a/b", Some(cwd), Some(home)), Some("/w/a/b".into()));
        assert_eq!(resolve("../b", Some(cwd), Some(home)), Some("/w/../b".into()));
        assert_eq!(resolve("/a", None, None), Some("/a".into()));
        assert_eq!(resolve("~/a", Some(cwd), Some(home)), Some("/Users/me/a".into()));
        assert_eq!(resolve("~", Some(cwd), Some(home)), Some("/Users/me".into()));
        assert_eq!(resolve("~other/a", Some(cwd), Some(home)), None);
        assert_eq!(resolve("a", None, Some(home)), None);
    }

    /// `find` asked until the lookups are in.
    fn settle(p: &mut Prober, woke: &Arc<AtomicUsize>, text: &str, at: usize, cwd: &Path) -> Option<Target> {
        let t = chars(text);
        for _ in 0..500 {
            let before = woke.load(Ordering::SeqCst);
            if let Some(found) = p.find(&t, at, Some(cwd)) {
                return Some(found);
            }
            if p.busy.load(Ordering::SeqCst) == 0 && woke.load(Ordering::SeqCst) == before {
                // Nothing in flight and nothing new: settled on no.
                if p.find(&t, at, Some(cwd)).is_none() && p.busy.load(Ordering::SeqCst) == 0 {
                    return None;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("lookups never finished");
    }

    #[test]
    fn only_paths_that_exist_are_links() {
        let root = std::env::temp_dir().join(format!("nyx-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src/sub dir")).unwrap();
        std::fs::write(root.join("src/main.rs"), "").unwrap();
        std::fs::write(root.join("Makefile"), "").unwrap();
        std::fs::write(root.join("a.rs:3"), "").unwrap();
        let woke = Arc::new(AtomicUsize::new(0));
        let w = woke.clone();
        let mut p = Prober::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        });
        let found = settle(&mut p, &woke, "error at src/main.rs:12:5: bad", 10, &root).unwrap();
        assert_eq!((found.path, found.dir, found.line, found.col, found.range), (root.join("src/main.rs"), false, Some(12), Some(5), 9..25));
        let found = settle(&mut p, &woke, "src/sub\\ dir", 0, &root).unwrap();
        assert_eq!((found.path, found.dir), (root.join("src/sub dir"), true));
        let found = settle(&mut p, &woke, "+++ b/src/main.rs", 5, &root).unwrap();
        assert_eq!(found.path, root.join("src/main.rs"));
        assert_eq!(found.range, 4..17);
        assert_eq!(settle(&mut p, &woke, "make: Makefile", 7, &root).unwrap().path, root.join("Makefile"));
        // A name that really has the colon wins over a line number.
        let found = settle(&mut p, &woke, "a.rs:3", 0, &root).unwrap();
        assert_eq!((found.path, found.line), (root.join("a.rs:3"), None));
        assert_eq!(settle(&mut p, &woke, "src/gone.rs and words", 2, &root), None);
        assert_eq!(settle(&mut p, &woke, "src/gone.rs and words", 13, &root), None);
        // Answers are kept while the line stays: moving along it asks
        // nothing more.
        let asked = woke.load(Ordering::SeqCst);
        for i in 0..11 {
            assert!(p.find(&chars("src/gone.rs and words"), i, Some(&root)).is_none());
        }
        assert_eq!(woke.load(Ordering::SeqCst), asked);
        assert_eq!(p.busy.load(Ordering::SeqCst), 0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_path_the_terminal_wrapped_is_found_whole() {
        let root = std::env::temp_dir().join(format!("nyx-paths-wrap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "").unwrap();
        // 12 columns: `src/main.rs:3` runs from row 0 onto row 1.
        let mut term = nyx_vt::Terminal::new(12, 4, nyx_vt::Config::default());
        term.advance(b"open src/main.rs:3 now");
        let woke = Arc::new(AtomicUsize::new(0));
        let w = woke.clone();
        let mut p = Prober::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        });
        let on_row_1 = nyx_vt::Point::new(1, 2);
        let mut found = None;
        for _ in 0..500 {
            found = link_at(&mut p, &term, on_row_1, Some(&root));
            if found.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (target, start, end) = found.expect("found");
        assert_eq!((target.path, target.line), (root.join("src/main.rs"), Some(3)));
        assert_eq!((start, end), (nyx_vt::Point::new(0, 5), nyx_vt::Point::new(1, 5)));
        // A row that was not wrapped ends the line.
        let mut term = nyx_vt::Terminal::new(12, 4, nyx_vt::Config::default());
        term.advance(b"open src/mai\r\nn.rs");
        assert!(link_at(&mut p, &term, nyx_vt::Point::new(1, 1), Some(&root)).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
