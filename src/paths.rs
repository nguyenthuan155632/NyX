//! File paths in terminal output, opened with ⌘-click: finding one under
//! the pointer, with the line and column that compilers, grep, tracebacks
//! and stack frames print with it; resolving it against the pane's
//! directory; and learning whether it exists without holding up the
//! window (a stat on a network volume can take long).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A path as written in the text, and where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    /// The path, unquoted and unescaped.
    pub path: String,
    pub line: Option<usize>,
    pub col: Option<usize>,
    /// The characters to underline: the path and its line and column.
    pub range: Range<usize>,
    /// Named from the root of a git repository (`a/x` of `git diff`
    /// without its prefix).
    pub root_relative: bool,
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
/// column, and how many characters they take. The parentheses are a
/// location only when the name goes no further after them: `foo(1).txt`
/// is a name.
fn location(text: &[char]) -> Option<(usize, Option<usize>, usize)> {
    let (line, col, len) = location_any(text)?;
    if text[0] == '(' {
        let ends = |i: usize| text.get(i).is_none_or(|&c| c == ':' || is_delim(c));
        if !(ends(len) || matches!(text[len], ',' | ';' | '.') && ends(len + 1)) {
            return None;
        }
    }
    Some((line, col, len))
}

fn location_any(text: &[char]) -> Option<(usize, Option<usize>, usize)> {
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
        let mut c = Candidate { path, range: open + 1..close, ..Default::default() };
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

/// `path` without `file://` (and a `localhost` host), percent-decoded:
/// Kotlin, Gradle and Vitest print files as URLs.
fn file_url(path: &str) -> Option<String> {
    let rest = path.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(h), Some(l)) = (bytes.get(i + 1).and_then(|&b| hex(b)), bytes.get(i + 2).and_then(|&b| hex(b)))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok().filter(|p| !p.contains('\0'))
}

/// A line (and column) written after a name and a space: Kotlin's
/// `Main.kt: (12, 5)`, webpack's `./src/index.js 12:5` (only after a name
/// with a `.` or `/`), Perl's and ShellCheck's `x.pl line 12`, bash's
/// `x.sh: line 12`. The line, the column and how many characters they take.
fn location_after(text: &[char], name: &[char]) -> Option<(usize, Option<usize>, usize)> {
    let starts = |at: usize, s: &str| s.chars().enumerate().all(|(i, c)| text.get(at + i) == Some(&c));
    let number = |from: usize| -> Option<(usize, usize)> {
        let len = text.get(from..)?.iter().take_while(|c| c.is_ascii_digit()).count();
        Some((digits(&text[from..from + len])?, from + len))
    };
    if starts(0, ": (")
        && let Some((line, col, len)) = location(&text[2..])
    {
        return Some((line, col, 2 + len));
    }
    let skip = usize::from(starts(0, ":"));
    if starts(skip, " line ")
        && let Some((line, end)) = number(skip + 6)
    {
        return Some((line, None, end));
    }
    if name.iter().any(|&c| c == '.' || c == '/')
        && starts(0, " ")
        && let Some((line, end)) = number(1)
        && text.get(end) == Some(&':')
        && let Some((col, end)) = number(end + 1)
        && text.get(end).is_none_or(|&c| c == '-' || c.is_whitespace())
    {
        return Some((line, Some(col), end));
    }
    None
}

/// Where the name before the first colon of `word` ends, when that is not
/// a line number: `grep -r`'s `src/main.rs:fn`, pytest's
/// `tests/a.py::test_one`. Not for the `://` of a URL.
fn colon_prefix(word: &[char], escaped: impl Fn(usize) -> bool) -> Option<usize> {
    let i = (1..word.len()).find(|&i| word[i] == ':' && !escaped(i))?;
    (word.get(i + 1..i + 3) != Some(&['/', '/'][..])).then_some(i)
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
    let mut end = word_end(text, at + 1, part);
    let numbers = text[start..end].iter().all(|c| c.is_ascii_digit() || *c == ',');
    // On the `12,5` of `path(12,5)`: the path before it.
    if numbers && start >= 2 && text[start - 1] == '(' && part(start - 2) && location(&text[start - 1..]).is_some() {
        let before: Vec<Candidate> = unquoted(text, start - 2).into_iter().filter(|c| c.range.contains(&at)).collect();
        if !before.is_empty() {
            return before;
        }
    }
    // `foo(1).txt`: parentheses inside the name.
    let in_parens = text.get(end) == Some(&'(') && location(&text[end..]).is_none()
        || start > 0 && text[start - 1] == ')'
        || numbers && start > 0 && text[start - 1] == '(';
    if in_parens && let Some((s, e)) = paren_run(text, start, end, part) {
        (start, end) = (s, e);
    }
    if end - start > MAX_LEN {
        return Vec::new();
    }
    let stop = trim_end(text, start, end);
    let word = &text[start..stop];
    let mut out = Vec::new();
    // A line and column after it: `path:12:5`, or `path(12,5)` just after.
    let mut colon = None;
    for (i, &c) in word.iter().enumerate().rev() {
        if c == ':' && i > 0 && !escaped(start + i) && location(&word[i..]).is_some_and(|(_, _, len)| i + len == word.len()) {
            colon = Some(i);
        }
    }
    let cand = |path: &[char], line: Option<usize>, col: Option<usize>, range: Range<usize>| Candidate {
        path: unescape(path),
        line,
        col,
        range,
        root_relative: false,
    };
    if let Some(i) = colon {
        let (line, col, _) = location(&word[i..]).unwrap_or((0, None, 0));
        // A name that really has the colon comes first.
        out.push(cand(word, None, None, start..stop));
        out.push(cand(&word[..i], Some(line), col, start..stop));
    } else if stop == end
        && let Some((line, col, len)) = location(&text[end..])
        && text[end] == '('
    {
        out.push(cand(word, Some(line), col, start..end + len));
    } else if let Some((i, line, col, len)) = glued_location(word, |i| escaped(start + i))
        && at < start + i + len
    {
        // `grep -n` and `rg -n`: the matched text straight after the line
        // (and column); Ruby's `from x.rb:12:in 'm'`.
        out.push(cand(word, None, None, start..stop));
        out.push(cand(&word[..i], Some(line), col, start..start + i + len));
    } else if let Some((line, col, len)) = location_after(&text[stop..], word) {
        out.push(cand(word, Some(line), col, start..stop + len));
    } else {
        out.push(cand(word, None, None, start..stop));
        // The name before a colon and text that is no line number, after
        // the whole word.
        if let Some(i) = colon_prefix(word, |i| escaped(start + i))
            && at < start + i
        {
            let name = &word[..trim_end(word, 0, i)];
            out.push(cand(name, None, None, start..start + name.len()));
        }
    }
    // `file:///x`: the path `/x`.
    for c in &mut out {
        if let Some(path) = file_url(&c.path) {
            c.path = path;
        }
    }
    // `a/x` and `b/x` of `git diff`: tried as `x` when not there as they are.
    let stripped: Vec<Candidate> = out
        .iter()
        .filter_map(|c| {
            let rest = c.path.strip_prefix("a/").or_else(|| c.path.strip_prefix("b/"))?;
            Some(Candidate { path: rest.to_string(), root_relative: true, ..c.clone() })
        })
        .collect();
    out.extend(stripped);
    out
}

/// Where the word that starts before `from` ends: at a character that is
/// not `part` of it. A backslash takes the character after it along, if
/// there is one.
fn word_end(text: &[char], from: usize, part: impl Fn(usize) -> bool) -> usize {
    let mut end = from;
    while end < text.len() && part(end) {
        end += if text[end] == '\\' && end + 1 < text.len() { 2 } else { 1 };
    }
    end.min(text.len())
}

/// Where `start..end` of `text` ends once trailing punctuation, which
/// belongs to the prose, is dropped; `..` and `x/.` keep their dots.
fn trim_end(text: &[char], start: usize, end: usize) -> usize {
    let escaped = |i: usize| i > 0 && text[i - 1] == '\\';
    let mut stop = end;
    while stop > start + 1 && !escaped(stop - 1) {
        let drop = match text[stop - 1] {
            ',' | ';' | ':' | '!' | '?' => true,
            '.' => !matches!(text[stop - 2], '.' | '/'),
            _ => false,
        };
        if !drop {
            break;
        }
        stop -= 1;
    }
    stop
}

/// The word at `start..end` taken on over the parentheses around and in
/// it, when they pair up: `foo(1).txt`. Brackets around the whole of it
/// belong to the prose.
fn paren_run(text: &[char], start: usize, end: usize, part: impl Fn(usize) -> bool) -> Option<(usize, usize)> {
    let inside = |i: usize| part(i) || matches!(text[i], '(' | ')');
    let mut s = start;
    while s > 0 && inside(s - 1) {
        s -= 1;
    }
    let mut e = word_end(text, end, inside);
    while s < e && text[s] == '(' {
        s += 1;
    }
    let count = |s: usize, e: usize, c: char| text[s..e].iter().filter(|&&x| x == c).count();
    while e > s && text[e - 1] == ')' && count(s, e, ')') > count(s, e, '(') {
        e -= 1;
    }
    let opens = count(s, e, '(');
    (opens > 0 && opens == count(s, e, ')') && s <= start && end <= e && (s, e) != (start, end)).then_some((s, e))
}

/// The first `:LINE` (or `:LINE:COL`) in `word` that more text follows
/// after a colon, as `grep -n` prints it: where it starts, the line, the
/// column and how many characters it takes.
fn glued_location(word: &[char], escaped: impl Fn(usize) -> bool) -> Option<(usize, usize, Option<usize>, usize)> {
    (1..word.len()).find_map(|i| {
        if word[i] != ':' || escaped(i) {
            return None;
        }
        let (line, col, len) = location(&word[i..])?;
        if word.get(i + len) == Some(&':') {
            return Some((i, line, col, len));
        }
        // `:12:5x`: the line alone, if a colon follows it.
        let len = 1 + word[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        (col.is_some() && word.get(i + len) == Some(&':')).then_some((i, line, None, len))
    })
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

/// A line of `git diff`, `git show` or `git log --stat` output, whose names
/// are relative to the repository's root.
fn diff_like(text: &[char]) -> bool {
    let line: String = text.iter().collect();
    let line = line.trim_start();
    let heads = ["diff --git ", "--- ", "+++ ", "rename from ", "rename to ", "copy from ", "copy to "];
    if heads.iter().any(|h| line.starts_with(h)) {
        return true;
    }
    // ` src/a.rs | 12 ++--` and ` x.png | Bin 0 -> 12 bytes`.
    line.split_once(" | ").is_some_and(|(_, after)| {
        let after = after.trim_start();
        after.starts_with("Bin ") || after.starts_with(|c: char| c.is_ascii_digit())
    })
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

/// A lookup that has not answered after this long is taken for hung (a
/// volume whose server is gone): it no longer counts among the busy ones,
/// and the volume it waits on (the path, on the system's own volume) is
/// not asked about again until it answers.
const HUNG: Duration = Duration::from_secs(3);

/// Most hung lookups let be; past it no more are started.
const MAX_HUNG: usize = 8;

/// The mount point a path is on and whether it is local.
type MountOf = Arc<dyn Fn(&Path) -> Option<(PathBuf, bool)> + Send + Sync>;
/// What is at a path, its last component not followed, asked of the file
/// system.
type Lstat = Arc<dyn Fn(&Path) -> Meta + Send + Sync>;

/// What `lstat` finds at a path.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Meta {
    Missing,
    File,
    Dir,
    /// A symbolic link to this.
    Link(PathBuf),
}

/// Told each path about to be asked about, with its mount: whether it may be.
type Ask<'a> = &'a mut dyn FnMut(&Path, Option<&(PathBuf, bool)>) -> bool;

/// Most symbolic links followed for one path.
const MAX_LINKS: usize = 32;

/// Results of lookups for one line of text in one directory.
#[derive(Default)]
struct Known {
    generation: u64,
    kinds: HashMap<PathBuf, Kind>,
    /// The root of the git repository the directory is in, once known.
    root: Option<Option<PathBuf>>,
}

/// Lookups under way.
#[derive(Default)]
struct Lookups {
    next: u64,
    running: HashMap<u64, Running>,
    /// Mount points a lookup hangs on, and paths on the system's own
    /// volume whose lookup hangs: nothing under them is asked about.
    hung: Vec<PathBuf>,
}

struct Running {
    started: Instant,
    /// What is disabled if it hangs: the mount point of the path it asks
    /// about, or the path itself on the system's own volume.
    key: Option<PathBuf>,
    hung: bool,
}

impl Lookups {
    /// Takes lookups running for longer than `hung_after` for hung, and
    /// counts those still busy and those hung.
    fn sweep(&mut self, now: Instant, hung_after: Duration) -> (usize, usize) {
        let (mut busy, mut hung) = (0, 0);
        for r in self.running.values_mut() {
            if !r.hung && now.saturating_duration_since(r.started) >= hung_after {
                r.hung = true;
                if let Some(m) = &r.key
                    && !self.hung.contains(m)
                {
                    self.hung.push(m.clone());
                }
            }
            if r.hung {
                hung += 1;
            } else {
                busy += 1;
            }
        }
        (busy, hung)
    }

    /// Lookup `id` is done: a volume it hung on answers again.
    fn done(&mut self, id: u64) {
        if let Some(r) = self.running.remove(&id)
            && r.hung
            && let Some(m) = r.key
        {
            self.hung.retain(|h| *h != m);
        }
    }
}

/// Whether paths exist, asked on threads of their own: the answer for a
/// line under the pointer comes back as `wake` is called, and is kept
/// while the pointer stays on that line (with the same directory), so
/// moving over it asks nothing more. Paths on volumes that are not local
/// are not asked about, also through a symbolic link: a stat there can
/// block for good.
pub struct Prober {
    key: Option<(Vec<char>, Option<PathBuf>)>,
    generation: u64,
    known: Arc<Mutex<Known>>,
    asked: HashSet<PathBuf>,
    asked_root: bool,
    lookups: Arc<Mutex<Lookups>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    home: Option<PathBuf>,
    mount_of: MountOf,
    lstat: Lstat,
    hung_after: Duration,
}

fn lstat(path: &Path) -> Meta {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => std::fs::read_link(path).map_or(Meta::Missing, Meta::Link),
        Ok(m) if m.is_dir() => Meta::Dir,
        Ok(_) => Meta::File,
        Err(_) => Meta::Missing,
    }
}

/// The mount points of the system's own volumes: a hang there disables the
/// path, not the volume (every user file is on it).
fn system_volume(mount: &Path) -> bool {
    mount == Path::new("/") || mount == Path::new("/System/Volumes/Data")
}

/// What is at absolute `path`, found one component at a time with its
/// symbolic links followed, so that the volume each component is on is
/// known before it is asked about: `ask` is told each path about to be
/// asked about with its mount, and says whether it may be. `seen` keeps
/// what was learnt for the next path.
fn walk(
    path: &Path,
    mount_of: &dyn Fn(&Path) -> Option<(PathBuf, bool)>,
    lstat: &dyn Fn(&Path) -> Meta,
    ask: Ask,
    seen: &mut HashMap<PathBuf, Meta>,
) -> Kind {
    use std::path::Component;
    if !path.is_absolute() {
        return Kind::Missing;
    }
    let mut todo: Vec<std::ffi::OsString> = Vec::new();
    let push = |todo: &mut Vec<std::ffi::OsString>, p: &Path| {
        for c in p.components().rev() {
            match c {
                Component::Normal(n) => todo.push(n.to_os_string()),
                Component::ParentDir => todo.push("..".into()),
                Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
            }
        }
    };
    push(&mut todo, path);
    let mut real = PathBuf::from("/");
    let mut kind = Kind::Dir;
    let mut links = 0;
    while let Some(name) = todo.pop() {
        if kind != Kind::Dir {
            return Kind::Missing;
        }
        if name == ".." {
            real.pop();
            continue;
        }
        let next = real.join(&name);
        let meta = match seen.get(&next) {
            Some(m) => m.clone(),
            None => {
                let mount = mount_of(&next);
                if mount.as_ref().is_some_and(|(_, local)| !local) || !ask(&next, mount.as_ref()) {
                    return Kind::Missing;
                }
                let m = lstat(&next);
                seen.insert(next.clone(), m.clone());
                m
            }
        };
        match meta {
            Meta::Missing => return Kind::Missing,
            Meta::File => kind = Kind::File,
            Meta::Dir => kind = Kind::Dir,
            Meta::Link(target) => {
                links += 1;
                if links > MAX_LINKS {
                    return Kind::Missing;
                }
                if target.is_absolute() {
                    real = PathBuf::from("/");
                }
                push(&mut todo, &target);
                continue;
            }
        }
        real = next;
    }
    kind
}

impl Prober {
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Prober {
            key: None,
            generation: 0,
            known: Arc::default(),
            asked: HashSet::new(),
            asked_root: false,
            lookups: Arc::default(),
            wake: Arc::new(wake),
            home: dirs::home_dir(),
            mount_of: Arc::new(crate::git::mount_of),
            lstat: Arc::new(lstat),
            hung_after: HUNG,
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
        self.asked_root = false;
        self.generation += 1;
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        known.generation = self.generation;
        known.kinds.clear();
        known.root = None;
    }

    /// The path under character `at` of `text`, a line of a pane in `cwd`,
    /// if it is known to exist. `None` too while that is not known yet:
    /// it is asked, and `wake` called once the answer is in. A relative
    /// path not in `cwd` is looked for in the root of its git repository
    /// too, when it is named from there (`a/x` of `git diff`, or a line of
    /// a diff or of `--stat`).
    pub fn find(&mut self, text: &[char], at: usize, cwd: Option<&Path>) -> Option<Target> {
        if self.key.as_ref().is_none_or(|(t, d)| t != text || d.as_deref() != cwd) {
            self.reset();
            self.key = Some((text.to_vec(), cwd.map(Path::to_path_buf)));
        }
        let mut ask = Vec::new();
        let mut ask_root = false;
        let mut found = None;
        // A likelier candidate not known yet comes first: wait for it.
        let mut waiting = false;
        let diff = diff_like(text);
        {
            let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            'candidates: for c in candidates(text, at) {
                let mut paths: Vec<PathBuf> = resolve(&c.path, cwd, self.home.as_deref()).into_iter().collect();
                let relative = !c.path.starts_with('~') && Path::new(&c.path).is_relative() && (c.root_relative || diff);
                if relative && let Some(cwd) = cwd {
                    match &known.root {
                        Some(Some(root)) if root != cwd => paths.push(root.join(&c.path)),
                        Some(_) => {}
                        None => ask_root = true,
                    }
                }
                for path in paths {
                    match known.kinds.get(&path) {
                        Some(Kind::Missing) => {}
                        Some(&kind) => {
                            if !waiting {
                                found = Some(Target { path, dir: kind == Kind::Dir, line: c.line, col: c.col, range: c.range });
                            }
                            break 'candidates;
                        }
                        None => {
                            waiting = true;
                            if !self.asked.contains(&path) {
                                ask.push(path);
                            }
                        }
                    }
                }
                // Not looked for in the repository's root yet.
                waiting |= relative && cwd.is_some() && known.root.is_none();
            }
        }
        let root_of = (ask_root && !self.asked_root).then(|| cwd.map(Path::to_path_buf)).flatten();
        if !ask.is_empty() || root_of.is_some() {
            self.ask(ask, root_of);
        }
        found
    }

    fn ask(&mut self, paths: Vec<PathBuf>, root_of: Option<PathBuf>) {
        let now = Instant::now();
        let id = {
            let mut lookups = self.lookups.lock().unwrap_or_else(|e| e.into_inner());
            let (busy, hung) = lookups.sweep(now, self.hung_after);
            if busy >= MAX_BUSY || hung >= MAX_HUNG {
                return;
            }
            let id = lookups.next;
            lookups.next += 1;
            lookups.running.insert(id, Running { started: now, key: None, hung: false });
            id
        };
        self.asked.extend(paths.iter().cloned());
        self.asked_root |= root_of.is_some();
        let (known, lookups, wake, generation) = (self.known.clone(), self.lookups.clone(), self.wake.clone(), self.generation);
        let (mount_of, lstat, home) = (self.mount_of.clone(), self.lstat.clone(), self.home.clone());
        let spawned = std::thread::Builder::new().name("nyx-paths".into()).spawn(move || {
            // Each path asked about: not under what a lookup hangs on, and
            // what this one would hang on is noted.
            let mut ask = |path: &Path, mount: Option<&(PathBuf, bool)>| -> bool {
                let mut l = lookups.lock().unwrap_or_else(|e| e.into_inner());
                if l.hung.iter().any(|h| path.starts_with(h)) {
                    return false;
                }
                let key = match mount {
                    Some((at, _)) if !system_volume(at) => at.clone(),
                    _ => path.to_path_buf(),
                };
                if let Some(r) = l.running.get_mut(&id) {
                    r.key = Some(key);
                }
                true
            };
            let mut seen = HashMap::new();
            let mut look = |path: &Path| walk(path, &*mount_of, &*lstat, &mut ask, &mut seen);
            if let Some(dir) = root_of {
                // Not the home directory or above: a dotfiles repository
                // there is no project.
                let root = dir
                    .ancestors()
                    .take_while(|d| home.as_deref().is_none_or(|h| !h.starts_with(d)))
                    .find(|d| look(&d.join(".git")) != Kind::Missing)
                    .map(Path::to_path_buf);
                let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
                if known.generation == generation {
                    known.root = Some(root);
                }
            }
            for path in paths {
                let kind = look(&path);
                let mut known = known.lock().unwrap_or_else(|e| e.into_inner());
                if known.generation != generation {
                    break;
                }
                known.kinds.insert(path, kind);
            }
            lookups.lock().unwrap_or_else(|e| e.into_inner()).done(id);
            wake();
        });
        if spawned.is_err() {
            self.lookups.lock().unwrap_or_else(|e| e.into_inner()).done(id);
        }
    }
}

/// Programs that wrap another command: the program after them is the one
/// that runs, and how many arguments of their own each takes a value.
fn wrapped(args: &[String]) -> &[String] {
    let name = |a: &String| a.rsplit('/').next().unwrap_or(a).to_string();
    let Some(first) = args.first() else {
        return args;
    };
    let with_value: &[&str] = match name(first).as_str() {
        "sudo" | "doas" => &["-u", "-g", "-C", "-D", "-h", "-p", "-r", "-t", "-U"],
        "env" => &["-u", "-C", "-S", "-P"],
        "nice" => &["-n"],
        "nohup" | "time" | "caffeinate" => &["-w", "-t"],
        _ => return args,
    };
    let mut i = 1;
    while i < args.len() {
        let a = &args[i];
        if with_value.contains(&a.as_str()) {
            i += 2;
        } else if a.starts_with('-') || (name(first) == "env" && a.contains('=')) {
            i += 1;
        } else {
            return wrapped(&args[i..]);
        }
    }
    &args[args.len()..]
}

/// The subcommand of `args` (a program and its arguments): the first that
/// is no option nor the value of one of `with_value`, and what follows it.
fn subcommand<'a>(args: &'a [String], with_value: &[&str]) -> Option<(&'a str, &'a [String])> {
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            return None;
        }
        if !a.starts_with('-') {
            return Some((a, &args[i + 1..]));
        }
        i += if with_value.contains(&a) { 2 } else { 1 };
    }
    None
}

/// Options of `run` that take a value (docker, podman, kubectl).
const RUN_OPTIONS: &[&str] = &[
    "-e", "--env", "-v", "--volume", "-p", "--publish", "--port", "--name", "-w", "--workdir", "-u", "--user", "--network",
    "--net", "--entrypoint", "-l", "--label", "--labels", "--mount", "--platform", "--env-file", "-h", "--hostname",
    "--add-host", "--cpus", "-m", "--memory", "--restart", "--pull", "--device", "--cap-add", "--cap-drop",
    "--security-opt", "--log-driver", "--log-opt", "--ulimit", "--tmpfs", "--dns", "--gpus", "--ipc", "--pid",
    "--shm-size", "--expose", "--link", "--volumes-from", "--stop-signal", "--runtime", "--cidfile", "--group-add",
    "-a", "--attach", "--image", "--overrides", "-n", "--namespace", "-c", "--container", "--context", "--kubeconfig",
];

/// Whether the options of `run` (up to the image) ask for a terminal
/// (`-i`, `-t`, `-it`, `--interactive`, `--tty`, `--stdin`), and not to
/// detach.
fn interactive(args: &[String]) -> bool {
    let mut asks = false;
    let mut i = 0;
    while let Some(a) = args.get(i) {
        let a = a.as_str();
        if a == "--" || !a.starts_with('-') {
            break;
        }
        i += if RUN_OPTIONS.contains(&a) { 2 } else { 1 };
        match a {
            "--interactive" | "--tty" | "--stdin" | "--interactive=true" | "--tty=true" | "--stdin=true" => asks = true,
            "-d" | "--detach" | "--detach=true" => return false,
            a if !a.starts_with("--") && !a.contains('=') && a.len() <= 4 => {
                let flags = &a[1..];
                if flags.contains('d') {
                    return false;
                }
                asks |= flags.contains('i') || flags.contains('t');
            }
            _ => {}
        }
    }
    asks
}

const CONTAINER_OPTIONS: &[&str] = &[
    "-c", "--context", "--config", "-H", "--host", "-l", "--log-level", "--connection", "--url", "--identity", "--root",
    "--runroot", "-n", "--namespace", "--address", "-a", "-f", "--file", "-p", "--project-name", "--project-directory",
    "--profile", "--env-file",
];

const KUBE_OPTIONS: &[&str] = &[
    "-n", "--namespace", "--context", "--cluster", "--kubeconfig", "--user", "-s", "--server", "--token", "--as",
    "--as-group", "--request-timeout", "--cache-dir", "--certificate-authority", "--client-certificate", "--client-key",
    "--tls-server-name", "-v", "--v", "--log-file", "--profile", "--profile-output", "--config",
];

/// docker, podman and the like: `exec`, `attach`, `logs`, an interactive
/// `run`, and the same under `compose` and `container`.
fn container_remote(args: &[String]) -> bool {
    let under = |rest: &[String], f: fn(&[String]) -> bool| {
        let mut sub = vec![String::new()];
        sub.extend_from_slice(rest);
        f(&sub)
    };
    match subcommand(args, CONTAINER_OPTIONS) {
        Some(("exec" | "attach" | "logs", _)) => true,
        Some(("run", rest)) => interactive(rest),
        Some(("start", rest)) => rest.iter().any(|a| matches!(a.as_str(), "-a" | "-i" | "-ai" | "-ia" | "--attach" | "--interactive")),
        Some(("container", rest)) => under(rest, container_remote),
        Some(("compose", rest)) => under(rest, compose_remote),
        Some(("machine", rest)) => rest.first().is_some_and(|a| a == "ssh"),
        _ => false,
    }
}

/// `docker compose`: `exec`, `attach`, `logs`, and `run` unless detached.
fn compose_remote(args: &[String]) -> bool {
    match subcommand(args, CONTAINER_OPTIONS) {
        Some(("exec" | "attach" | "logs", _)) => true,
        Some(("run", rest)) => !rest.iter().take_while(|a| a.starts_with('-')).any(|a| a == "-d" || a == "--detach"),
        _ => false,
    }
}

/// Whether a program run with `args` (its name first, as `ps` shows it)
/// prints what another machine (or a container) prints: the paths in its
/// output are not on this disk. `ssh` and the like always; docker,
/// kubectl and the like only to run something inside (`exec`, `logs`, an
/// interactive `run`), not to build or apply local files.
pub fn is_remote(args: &[String]) -> bool {
    let args = wrapped(args);
    let Some(first) = args.first() else {
        return false;
    };
    let name = first.rsplit('/').next().unwrap_or(first);
    let name = name.strip_prefix('-').unwrap_or(name);
    let has = |word: &str| args[1..].iter().any(|a| a == word);
    let sub = || subcommand(args, &[]).map(|(s, _)| s);
    match name {
        "ssh" | "autossh" | "sshpass" | "mosh" | "mosh-client" | "et" | "telnet" | "nsenter" | "lima" => true,
        "docker" | "podman" | "nerdctl" | "finch" => container_remote(args),
        "docker-compose" | "podman-compose" => compose_remote(args),
        "kubectl" | "oc" => match subcommand(args, KUBE_OPTIONS) {
            Some(("exec" | "attach" | "logs" | "debug" | "rsh", _)) => true,
            // `kubectl run NAME --image=x -it`: options after the name too.
            Some(("run", rest)) => rest
                .iter()
                .take_while(|a| *a != "--")
                .any(|a| matches!(a.as_str(), "-i" | "-t" | "-it" | "-ti" | "--stdin" | "--tty" | "--attach")),
            _ => false,
        },
        "lxc" | "incus" => matches!(sub(), Some("exec" | "shell" | "console")),
        "gcloud" => has("ssh"),
        "aws" => has("ssm") && has("start-session") || has("ecs") && has("execute-command"),
        "az" => sub() == Some("ssh"),
        "vagrant" | "colima" | "minikube" | "tsh" | "fly" | "flyctl" => sub() == Some("ssh"),
        "multipass" => matches!(sub(), Some("shell" | "exec")),
        "limactl" => matches!(sub(), Some("shell")),
        "orbctl" => matches!(sub(), Some("shell" | "run" | "ssh")),
        // `orb` alone or with a command runs it in the Linux machine.
        "orb" => !matches!(
            sub(),
            Some(
                "start" | "stop" | "restart" | "status" | "list" | "ls" | "create" | "delete" | "rm" | "info"
                    | "config" | "update" | "version" | "help" | "default" | "logs" | "pull" | "push" | "clone"
                    | "rename" | "export" | "import" | "docker" | "k8s" | "reset"
            )
        ),
        _ => false,
    }
}

/// Whether a program named `name` may print what another machine prints,
/// when its arguments cannot be read: docker, kubectl and the like count.
pub fn is_remote_name(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    is_remote(&[name.to_string()])
        || matches!(
            base,
            "docker" | "podman" | "nerdctl" | "finch" | "kubectl" | "oc" | "lxc" | "incus" | "gcloud" | "aws" | "vagrant"
                | "colima" | "multipass" | "limactl" | "orbctl" | "tsh" | "docker-compose" | "podman-compose"
        )
}

/// Most command blocks remembered per pane.
const MAX_BLOCKS: usize = 256;

/// Rows looked through for the shell's mark above a row.
const MAX_SCAN: u64 = 10_000;

/// Where each command of a pane ran: the directory relative paths in its
/// output are in, by the absolute row its output starts on (OSC 133;C).
#[derive(Default)]
pub struct Blocks {
    list: std::collections::VecDeque<Block>,
    /// The terminal's width the rows were counted at: a reflow moves them.
    cols: usize,
    /// While a program on another machine runs: its block, and the blocks a
    /// shell over there opened inside it, not ended yet. 0 otherwise.
    remote_depth: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct Block {
    start: u64,
    cwd: Option<PathBuf>,
    open: bool,
    /// A program on another machine ran in the foreground meanwhile.
    remote: bool,
    /// The shell's mark still on the start row: an output start, or the
    /// command's end when its one row of output did not end in a newline.
    mark: Mark,
    /// When it was started.
    at: Instant,
}

/// The shell's mark on a block's start row, as last seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    None,
    Output,
    End,
}

impl Mark {
    fn of(m: nyx_vt::SemanticMark) -> Mark {
        match m {
            nyx_vt::SemanticMark::OutputStart => Mark::Output,
            nyx_vt::SemanticMark::CommandEnd(_) => Mark::End,
            _ => Mark::None,
        }
    }
}

/// The directory relative paths at a row are in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Base {
    /// Where the command that printed it ran.
    Dir(Option<PathBuf>),
    /// The shell's directory now.
    Current,
    /// Output from another machine: no paths there.
    Remote,
}

impl Blocks {
    /// A command started in `cwd`, its output on absolute row `start` (the
    /// rows brought up to date with `sync` first). Inside a program on
    /// another machine it is a command of a shell over there: remote too.
    pub fn started(&mut self, start: u64, cwd: Option<PathBuf>) {
        let remote = self.remote_depth > 0;
        if remote {
            self.remote_depth += 1;
        }
        if let Some(last) = self.list.back_mut() {
            last.open = false;
        }
        let start = start.max(self.list.back().map_or(0, |b| b.start));
        self.list.push_back(Block { start, cwd, open: true, remote, mark: Mark::Output, at: Instant::now() });
        if self.list.len() > MAX_BLOCKS {
            self.list.pop_front();
        }
    }

    /// A command ended; `remote_in_front` when a program on another machine
    /// is still in the foreground, so that this end came from a shell over
    /// there and the program's own block goes on.
    pub fn ended(&mut self, remote_in_front: bool) {
        if let Some(last) = self.list.back_mut() {
            last.open = false;
        }
        if !remote_in_front {
            // The program is gone: whatever its shell did not end ends.
            self.remote_depth = 0;
        } else if self.remote_depth > 1 {
            // A command over there; the program's own block goes on.
            self.remote_depth -= 1;
        }
    }

    /// A program on another machine runs in the foreground now.
    pub fn saw_remote(&mut self) {
        if let Some(last) = self.list.back_mut().filter(|b| b.open) {
            last.remote = true;
            self.remote_depth = self.remote_depth.max(1);
        }
    }

    /// A program on another machine was seen in the foreground at `at`:
    /// news only for a block started before then.
    pub fn saw_remote_at(&mut self, at: Instant) {
        if self.list.back().is_some_and(|b| b.at <= at) {
            self.saw_remote();
        }
    }

    /// Forget blocks whose output is all gone from the scrollback, older
    /// than absolute row `oldest`.
    pub fn prune(&mut self, oldest: u64) {
        while self.list.len() >= 2 && self.list[1].start <= oldest {
            self.list.pop_front();
        }
    }

    /// Bring the rows up to date with the terminal, `cols` wide now, whose
    /// oldest row held is `oldest` and whose marks `mark_at` reads;
    /// `marks` gives every row with an output start or a command end
    /// (ascending) and the cursor's row. After a reflow the rows have
    /// moved: each block whose mark was still there takes the marks in turn
    /// from the last; one whose start row is gone keeps the rows at the
    /// top; a block without output keeps no rows.
    pub fn sync(
        &mut self,
        cols: usize,
        oldest: u64,
        mark_at: impl Fn(u64) -> nyx_vt::SemanticMark,
        marks: impl FnOnce() -> (Vec<(u64, nyx_vt::SemanticMark)>, u64),
    ) {
        if self.list.is_empty() {
            self.cols = cols;
            return;
        }
        if cols == self.cols {
            for b in &mut self.list {
                // A start row gone from the scrollback keeps what it had.
                if b.start >= oldest {
                    b.mark = Mark::of(mark_at(b.start));
                }
            }
            return;
        }
        self.cols = cols;
        let (mut marks, mut next) = marks();
        for b in self.list.iter_mut().rev() {
            b.start = match b.mark {
                Mark::None => next,
                // Past the ends of output rows to its own start.
                Mark::Output => loop {
                    match marks.pop() {
                        Some((r, m)) if Mark::of(m) == Mark::Output => break r.min(next),
                        Some(_) => {}
                        None => break 0,
                    }
                },
                Mark::End => marks.pop().map_or(0, |(r, _)| r.min(next)),
            };
            next = b.start;
        }
    }

    /// Where relative paths at absolute row `row` are. `in_output` tells
    /// whether the shell's nearest mark above it starts output (rather
    /// than a prompt), `None` when there is none near.
    pub fn base(&self, row: u64, in_output: Option<bool>) -> Base {
        let after = self.list.partition_point(|b| b.start <= row);
        if in_output == Some(false) {
            // A prompt and the command typed at it: where it runs.
            return self.list.get(after).map_or(Base::Current, |b| Base::Dir(b.cwd.clone()));
        }
        match after.checked_sub(1).map(|i| &self.list[i]) {
            Some(b) if b.remote => Base::Remote,
            Some(b) => Base::Dir(b.cwd.clone()),
            None => Base::Current,
        }
    }
}

/// Whether row `row` is in a command's output: the shell's nearest mark at
/// or above it (`mark_at` reads them) starts output, or ends it on this
/// row (output whose last row has no newline). `None` when there is no
/// mark within `MAX_SCAN` rows, or above `oldest`.
pub fn in_output(row: u64, oldest: u64, mark_at: impl Fn(u64) -> nyx_vt::SemanticMark) -> Option<bool> {
    use nyx_vt::SemanticMark as M;
    let low = oldest.max(row.saturating_sub(MAX_SCAN));
    (low..=row).rev().find_map(|r| match mark_at(r) {
        M::None => None,
        M::OutputStart => Some(true),
        M::CommandEnd(_) if r == row => Some(true),
        _ => Some(false),
    })
}

/// The absolute row a command's output starts on, read back from the
/// cursor's row `cursor` (`mark_at` reads the shell's marks), the command
/// still running or, when `finished`, done since.
pub fn output_start(cursor: u64, oldest: u64, finished: bool, mark_at: impl Fn(u64) -> nyx_vt::SemanticMark) -> u64 {
    use nyx_vt::SemanticMark as M;
    let low = oldest.max(cursor.saturating_sub(MAX_SCAN));
    // Done: past the marks of its end and of the next prompt first.
    let mut ended = !finished;
    for r in (low..=cursor).rev() {
        match mark_at(r) {
            M::None => {}
            M::OutputStart => return r,
            M::InputStart if !ended => {}
            M::PromptStart | M::CommandEnd(_) if !ended => ended = true,
            // Output that did not end its row: the end is on that row.
            M::CommandEnd(_) => {}
            // The prompt it was typed at: no output.
            _ => return (r + 1).min(cursor),
        }
    }
    cursor
}

/// The shell's mark on absolute row `abs` of `term`.
fn mark_on(term: &nyx_vt::Terminal, abs: u64) -> nyx_vt::SemanticMark {
    term.row(term.line_of_abs(abs)).map_or(nyx_vt::SemanticMark::None, |r| r.mark())
}

/// The absolute row of the oldest row `term` holds.
fn oldest_row(term: &nyx_vt::Terminal) -> u64 {
    term.abs_line(-(term.history_len() as i32))
}

/// `blocks` brought up to date with the rows of `term`.
fn sync_blocks(blocks: &mut Blocks, term: &nyx_vt::Terminal) {
    blocks.sync(
        term.cols(),
        oldest_row(term),
        |abs| mark_on(term, abs),
        || {
            let marks = term.semantic_marks();
            let marks = marks
                .into_iter()
                .filter(|(_, m)| Mark::of(*m) != Mark::None)
                .map(|(line, m)| (term.abs_line(line), m))
                .collect();
            (marks, term.abs_line(term.cursor().line as i32))
        },
    );
    blocks.prune(oldest_row(term));
}

/// A command started in `term`, in `cwd`, its output on absolute row
/// `abs_row` as the terminal told when it read the shell's mark; when no
/// mark is on that row any more (the rows moved since), read back from the
/// cursor, the command having ended since if `finished`. Programs on the
/// alternate screen leave no output in the scrollback.
pub fn command_started(blocks: &mut Blocks, term: &nyx_vt::Terminal, cwd: Option<PathBuf>, abs_row: u64, finished: bool) {
    if term.mode().contains(nyx_vt::TermMode::ALT_SCREEN) {
        return;
    }
    sync_blocks(blocks, term);
    let oldest = oldest_row(term);
    let cursor = term.abs_line(term.cursor().line as i32);
    let start = if abs_row < oldest || abs_row <= cursor && mark_on(term, abs_row) != nyx_vt::SemanticMark::None {
        abs_row
    } else {
        output_start(cursor, oldest, finished, |abs| mark_on(term, abs))
    };
    blocks.started(start, cwd);
    if start >= oldest
        && let Some(b) = blocks.list.back_mut()
    {
        b.mark = Mark::of(mark_on(term, b.start));
    }
}

/// Where relative paths at `point` of `term` are.
pub fn base_at(blocks: &mut Blocks, term: &nyx_vt::Terminal, point: nyx_vt::Point) -> Base {
    if term.mode().contains(nyx_vt::TermMode::ALT_SCREEN) {
        return Base::Current;
    }
    sync_blocks(blocks, term);
    let row = term.abs_line(point.line);
    blocks.base(row, in_output(row, oldest_row(term), |abs| mark_on(term, abs)))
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
    // A guard against a panic in the parser: no link rather than no app.
    let target = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| prober.find(&text, at, cwd))).ok()??;
    let start = chars.get(target.range.start)?.1;
    let end = chars.get(target.range.end.checked_sub(1)?)?.1;
    Some((target, start, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    impl Prober {
        /// Lookups not done yet, hung ones too.
        fn running(&self) -> usize {
            self.lookups.lock().unwrap().running.len()
        }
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
            if p.running() == 0 && woke.load(Ordering::SeqCst) == before {
                // Nothing in flight and nothing new: settled on no.
                if p.find(&t, at, Some(cwd)).is_none() && p.running() == 0 {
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
        assert_eq!(p.running(), 0);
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

    /// Plain words, digits, path punctuation, quotes, brackets, escapes,
    /// combining and wide characters, controls.
    const ALPHABET: &[char] = &[
        'a', 'b', 'Z', '0', '1', '9', '/', '.', ':', ':', '(', ')', ',', ' ', '\t', '\\', '"', '\'', '`', '[', ']', '<', '>',
        '~', '-', '=', '\u{301}', '日', '😀', '\u{200d}', '\0', '\x1b', '\n', '+', '$', '@', '#', 'é', '\u{FFFD}',
    ];

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
            xs[(self.next() % xs.len() as u64) as usize]
        }
    }

    /// Every candidate anywhere in `text` is a path to ask about whose
    /// underline is in the text, under the pointer (or the quote or
    /// trailing punctuation it is on).
    fn check(text: &[char]) {
        let s: String = text.iter().collect();
        for at in 0..=text.len() + 1 {
            let Ok(out) = std::panic::catch_unwind(|| candidates(text, at)) else {
                panic!("candidates panicked on {s:?} at {at}");
            };
            for c in out {
                assert!(c.range.start < c.range.end && c.range.end <= text.len(), "range {:?} out of {s:?} at {at}", c.range);
                let near = c.range.contains(&at)
                    || at >= c.range.end && text[c.range.end..=at].iter().all(|ch| ",;:!?.".contains(*ch))
                    || at < text.len() && "\"'`".contains(text[at]) && (at + 1 == c.range.start || at == c.range.end);
                assert!(near, "at {at} outside {:?} of {s:?}: {c:?}", c.range);
                assert!(!c.path.is_empty());
            }
        }
    }

    #[test]
    fn any_text_gives_sound_candidates() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..200_000 {
            let len = (rng.next() % 40) as usize;
            let text: Vec<char> = (0..len).map(|_| rng.pick(ALPHABET)).collect();
            check(&text);
        }
    }

    #[test]
    fn long_and_odd_lines() {
        for s in [
            "a/".repeat(6000),
            ":".repeat(3000),
            "\"".repeat(5000),
            "x.rs:99999999999999999999999:1".into(),
            "x.rs(99999999999999999999999,5)".into(),
            "abc\\".into(),
            "\\".into(),
            "((((((a".into(),
            "a(1,".into(),
            "a(1, ".into(),
            "(1,2)".into(),
            "x(1,2)(3,4)".into(),
        ] {
            check(&chars(&s));
        }
    }

    #[test]
    fn a_word_ending_in_a_backslash_at_the_end_of_the_line() {
        // C macros with their `\` at the right margin.
        for s in ["abc\\", "C:\\dir\\", "a\\\\", "x = a+b\\"] {
            let t = chars(s);
            for at in 0..t.len() {
                for c in candidates(&t, at) {
                    assert!(c.range.end <= t.len(), "{s:?} at {at}: {c:?}");
                }
            }
        }
        assert_eq!(at("see abc\\", "    ^"), [one("abc", None, None, "abc\\")]);
    }

    #[test]
    fn hovering_a_line_that_ends_in_a_backslash() {
        // 12 columns: the line fills the row and ends in a backslash.
        let mut term = nyx_vt::Terminal::new(12, 4, nyx_vt::Config::default());
        term.advance(b"#define X \\\\\r\n");
        term.advance(b"    x = a+b\\\r\n");
        let mut p = Prober::new(|| {});
        let cwd = std::env::temp_dir();
        for col in 0..12 {
            link_at(&mut p, &term, nyx_vt::Point::new(1, col), Some(&cwd));
            link_at(&mut p, &term, nyx_vt::Point::new(0, col), Some(&cwd));
        }
    }

    #[test]
    fn grep_output_glues_the_text_to_the_line() {
        assert_eq!(
            at("src/a.rs:12:let x = 1;", "^"),
            [one("src/a.rs:12:let", None, None, "src/a.rs:12:let"), one("src/a.rs", Some(12), None, "src/a.rs:12")]
        );
        assert_eq!(at("src/a.rs:12:fn main() {", "  ^")[1], one("src/a.rs", Some(12), None, "src/a.rs:12"));
        assert_eq!(at("src/a.rs:12:5:let x", "         ^")[1], one("src/a.rs", Some(12), Some(5), "src/a.rs:12:5"));
        assert_eq!(at("src/a.rs:12:5x:y", "^")[1], one("src/a.rs", Some(12), None, "src/a.rs:12"));
        // Ruby.
        assert_eq!(at("\tfrom /x/a.rb:12:in 'm'", "      ^")[1], one("/x/a.rb", Some(12), None, "/x/a.rb:12"));
        assert_eq!(at("\tfrom /x/a.rb:12:in `m'", "      ^")[1], one("/x/a.rb", Some(12), None, "/x/a.rb:12"));
        // On the matched text after it: that is not the path.
        assert_eq!(at("src/a.rs:12:let x", "            ^"), [one("src/a.rs:12:let", None, None, "src/a.rs:12:let")]);
    }

    #[test]
    fn parentheses_in_a_name() {
        for mark in ["      ^", "        ^", "          ^", "             ^"] {
            assert_eq!(at("saved foo(1).txt now", mark), [one("foo(1).txt", None, None, "foo(1).txt")], "{mark}");
        }
        assert_eq!(at("(foo(1).txt)", " ^"), [one("foo(1).txt", None, None, "foo(1).txt")]);
        assert_eq!(at("foo(1).txt:3", "^")[1], one("foo(1).txt", Some(3), None, "foo(1).txt:3"));
        // A location goes on to the end of the word, a delimiter or a colon.
        assert_eq!(at("a.c(7), b.c(8)", "^"), [one("a.c", Some(7), None, "a.c(7)")]);
        assert_eq!(at("x a.c(7).", "  ^"), [one("a.c", Some(7), None, "a.c(7)")]);
        // Java stack frames.
        assert_eq!(at("\tat com.x.Foo.bar(Foo.java:12)", "                  ^")[1], one("Foo.java", Some(12), None, "Foo.java:12"));
    }

    #[test]
    fn numbers_in_parentheses_that_are_no_location() {
        assert!(at("README(3 days)", "       ^").is_empty());
        assert!(at("foo(90", "    ^").is_empty());
        assert!(at("foo(90,", "    ^").is_empty());
        assert_eq!(at("README(3 days)", "^"), [one("README", None, None, "README")]);
        // On the numbers of a location: the path before it.
        assert_eq!(at("a.ts(12,5): x", "      ^"), [one("a.ts", Some(12), Some(5), "a.ts(12,5)")]);
    }

    /// A prober whose file system hangs for good on paths under `/hang`,
    /// takes `/remote` for a volume that is not local, and has `/w/a.rs`.
    fn fake_prober(asked: Arc<Mutex<Vec<PathBuf>>>) -> Prober {
        let mut p = Prober::new(|| {});
        p.hung_after = Duration::from_millis(50);
        p.mount_of = Arc::new(|path: &Path| {
            Some(if path.starts_with("/hang") {
                ("/hang".into(), true)
            } else if path.starts_with("/remote") {
                ("/remote".into(), false)
            } else {
                ("/".into(), true)
            })
        });
        p.lstat = Arc::new(move |path: &Path| {
            asked.lock().unwrap().push(path.to_path_buf());
            if path.starts_with("/hang") {
                std::thread::sleep(Duration::from_secs(3600));
            }
            fake_fs(path)
        });
        p
    }

    /// `/w/a.rs` in `/w`, nothing else.
    fn fake_fs(path: &Path) -> Meta {
        if path == Path::new("/w/a.rs") {
            Meta::File
        } else if path == Path::new("/w") {
            Meta::Dir
        } else {
            Meta::Missing
        }
    }

    fn poll(p: &mut Prober, text: &str, at: usize, cwd: &str) -> Option<Target> {
        let t = chars(text);
        for _ in 0..200 {
            if let Some(found) = p.find(&t, at, Some(Path::new(cwd))) {
                return Some(found);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }

    #[test]
    fn hung_lookups_do_not_end_path_links() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut p = fake_prober(asked.clone());
        // More lines on the dead volume than there are lookups at once.
        for i in 0..2 * MAX_BUSY {
            let line = format!("/hang/{i}/x.rs");
            assert!(poll(&mut p, &line, 1, "/hang").is_none());
        }
        let found = poll(&mut p, "see a.rs", 5, "/w").expect("a local file is found");
        assert_eq!(found.path, Path::new("/w/a.rs"));
        // The volume that hung is not asked about again, and few threads
        // are left waiting on it.
        let before = asked.lock().unwrap().len();
        assert!(poll(&mut p, "/hang/9/y.rs", 1, "/w").is_none());
        assert!(asked.lock().unwrap()[before..].iter().all(|a| !a.starts_with("/hang")));
        assert!(p.running() <= MAX_BUSY);
    }

    #[test]
    fn paths_on_volumes_that_are_not_local_are_not_asked_about() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut p = fake_prober(asked.clone());
        let t = chars("/remote/a.rs");
        for _ in 0..50 {
            assert!(p.find(&t, 1, Some(Path::new("/w"))).is_none());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(asked.lock().unwrap().iter().all(|a| !a.starts_with("/remote")));
    }

    /// A prober whose file system is like the real one: every path is on
    /// `/` by name (the user's files are under `/` too: `/Users` is a
    /// firmlink into the Data volume), `/w/nas` is a link into a dead
    /// network volume whose lookup hangs for good (the volume is taken for
    /// local, as an automounted one can be), and `/w/a.rs` is there.
    fn root_prober() -> Prober {
        let mut p = Prober::new(|| {});
        p.hung_after = Duration::from_millis(50);
        p.mount_of = Arc::new(|_: &Path| Some(("/".into(), true)));
        p.lstat = Arc::new(|path: &Path| {
            if path.starts_with("/w/nas") {
                std::thread::sleep(Duration::from_secs(3600));
            }
            fake_fs(path)
        });
        p
    }

    #[test]
    fn a_hung_lookup_under_root_leaves_other_paths_links() {
        let mut p = root_prober();
        assert!(poll(&mut p, "/w/nas/x.rs", 1, "/w").is_none());
        std::thread::sleep(Duration::from_millis(100));
        let found = poll(&mut p, "see a.rs", 5, "/w");
        assert_eq!(found.map(|t| t.path), Some(PathBuf::from("/w/a.rs")));
        // The path that hung is still left alone.
        assert!(poll(&mut p, "/w/nas/y.rs", 1, "/w").is_none());
        assert!(p.lookups.lock().unwrap().hung.iter().all(|h| h != Path::new("/")));
    }

    #[test]
    fn links_into_volumes_that_are_not_local_are_not_followed_there() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut p = fake_prober(asked.clone());
        // `/w/nas` links to `/remote/share`, `/w/b.rs` to `a.rs`.
        let log = asked.clone();
        p.lstat = Arc::new(move |path: &Path| {
            log.lock().unwrap().push(path.to_path_buf());
            match path.to_str().unwrap() {
                "/w/nas" => Meta::Link("/remote/share".into()),
                "/w/b.rs" => Meta::Link("a.rs".into()),
                "/w/loop" => Meta::Link("/w/loop".into()),
                _ => fake_fs(path),
            }
        });
        assert!(poll(&mut p, "nas/x.rs", 1, "/w").is_none());
        assert_eq!(poll(&mut p, "b.rs", 1, "/w").map(|t| t.path), Some(PathBuf::from("/w/b.rs")));
        assert!(poll(&mut p, "loop/x", 1, "/w").is_none());
        assert!(asked.lock().unwrap().iter().all(|a| !a.starts_with("/remote")), "{:?}", asked.lock().unwrap());
    }

    #[test]
    fn walking_a_path() {
        let fs = |path: &Path| match path.to_str().unwrap() {
            "/a" | "/a/b" | "/c" => Meta::Dir,
            "/a/b/f" => Meta::File,
            "/a/up" => Meta::Link("../c".into()),
            "/a/abs" => Meta::Link("/a/b".into()),
            _ => Meta::Missing,
        };
        let mount = |_: &Path| Some((PathBuf::from("/"), true));
        let kind = |p: &str| walk(Path::new(p), &mount, &fs, &mut |_, _| true, &mut HashMap::new());
        assert_eq!(kind("/a/b/f"), Kind::File);
        assert_eq!(kind("/a/b"), Kind::Dir);
        assert_eq!(kind("/"), Kind::Dir);
        assert_eq!(kind("/a/up"), Kind::Dir);
        assert_eq!(kind("/a/abs/f"), Kind::File);
        assert_eq!(kind("/a/b/../b/./f"), Kind::File);
        assert_eq!(kind("/a/b/f/x"), Kind::Missing);
        assert_eq!(kind("/a/nope/f"), Kind::Missing);
        assert_eq!(kind("relative"), Kind::Missing);
        // The real file system, through the temporary directory's links.
        let dir = std::env::temp_dir().join(format!("nyx-paths-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("d")).unwrap();
        std::fs::write(dir.join("d/f"), "").unwrap();
        std::os::unix::fs::symlink("d", dir.join("l")).unwrap();
        let real = |p: &Path| walk(p, &crate::git::mount_of, &lstat, &mut |_, _| true, &mut HashMap::new());
        assert_eq!(real(&dir.join("l/f")), Kind::File);
        assert_eq!(real(&dir.join("l")), Kind::Dir);
        assert_eq!(real(&dir.join("l/g")), Kind::Missing);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// By name, a file in the home directory is on `/`.
    #[test]
    fn home_is_under_the_root_mount_by_name() {
        let home = dirs::home_dir().unwrap();
        let (at, local) = crate::git::mount_of(&home.join("x")).unwrap();
        assert!(local);
        assert_eq!(at, Path::new("/"), "mount point of {}", home.display());
    }

    #[test]
    fn a_path_from_the_root_of_the_repository() {
        let root = std::env::temp_dir().join(format!("nyx-paths-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("sub/src")).unwrap();
        std::fs::write(root.join("src.rs"), "").unwrap();
        std::fs::write(root.join("sub/src/x.rs"), "").unwrap();
        std::fs::write(root.join("sub/x.rs"), "").unwrap();
        let woke = Arc::new(AtomicUsize::new(0));
        let w = woke.clone();
        let mut p = Prober::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        });
        let sub = root.join("sub");
        // `git diff` in `sub` names files from the root.
        let found = settle(&mut p, &woke, "+++ b/sub/src/x.rs", 5, &sub).unwrap();
        assert_eq!(found.path, root.join("sub/src/x.rs"));
        assert_eq!(settle(&mut p, &woke, " src.rs | 2 +-", 2, &sub).unwrap().path, root.join("src.rs"));
        // In the directory first.
        assert_eq!(settle(&mut p, &woke, "x.rs:3", 0, &sub).unwrap().path, sub.join("x.rs"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_same_named_file_at_the_root_is_another_file() {
        let root = std::env::temp_dir().join(format!("nyx-paths-root-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("Makefile"), "").unwrap();
        let woke = Arc::new(AtomicUsize::new(0));
        let w = woke.clone();
        let mut p = Prober::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        });
        let sub = root.join("sub");
        // `git status` in sub: sub/Makefile was deleted.
        let found = settle(&mut p, &woke, "\tdeleted:    Makefile", 15, &sub);
        // `rm -v` in sub.
        let removed = settle(&mut p, &woke, "Makefile", 1, &sub);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(found.map(|t| t.path), None, "root/Makefile is another file");
        assert_eq!(removed.map(|t| t.path), None);
    }

    #[test]
    fn no_repository_root_at_or_above_home() {
        let Some(home) = dirs::home_dir() else {
            return;
        };
        // Lookups that would find `~/.git` and `/.git` answer no without
        // asking: only paths below the home directory are asked about.
        let asked = Arc::new(Mutex::new(Vec::new()));
        let mut p = Prober::new(|| {});
        let log = asked.clone();
        p.lstat = Arc::new(move |path: &Path| {
            log.lock().unwrap().push(path.to_path_buf());
            Meta::Dir
        });
        let cwd = home.join("nyx-no-such-dir");
        let t = chars("+++ b/x.rs");
        for _ in 0..100 {
            p.find(&t, 6, Some(&cwd));
            if p.running() == 0 && p.known.lock().unwrap().root.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(p.known.lock().unwrap().root, Some(Some(cwd.clone())));
        let asked = asked.lock().unwrap();
        let gits: Vec<&PathBuf> = asked.iter().filter(|a| a.ends_with(".git")).collect();
        assert_eq!(gits, [&cwd.join(".git")]);
        // From the home directory itself: no root at all.
        let mut p = Prober::new(|| {});
        p.lstat = Arc::new(|_: &Path| Meta::Dir);
        for _ in 0..100 {
            p.find(&t, 6, Some(&home));
            if p.running() == 0 && p.known.lock().unwrap().root.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(p.known.lock().unwrap().root, Some(None));
    }

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn remote_programs() {
        for line in [
            "ssh host",
            "/usr/bin/ssh -p 22 host",
            "mosh-client",
            "mosh host",
            "et host",
            "telnet host",
            "nsenter -t 1",
            "autossh host",
            "sshpass -p x ssh host",
            "docker exec -it c sh",
            "docker --context prod exec c ls",
            "docker run -it --rm alpine",
            "docker run --rm -e A=1 -it alpine",
            "docker attach c",
            "docker logs -f c",
            "docker compose exec web sh",
            "docker compose run web",
            "docker-compose logs",
            "docker container exec c ls",
            "podman exec c ls",
            "podman machine ssh",
            "kubectl exec -it pod -- sh",
            "kubectl -n prod logs pod",
            "kubectl run x --image=alpine -it",
            "oc rsh pod",
            "oc exec pod -- ls",
            "lxc exec c -- bash",
            "incus shell c",
            "gcloud compute ssh vm",
            "aws ssm start-session --target i-1",
            "vagrant ssh",
            "colima ssh",
            "multipass shell",
            "limactl shell default",
            "lima",
            "orb",
            "orb -m ubuntu ls",
            "orbctl shell",
            "tsh ssh root@host",
            "sudo docker exec c ls",
            "sudo -u root ssh host",
            "env A=1 ssh host",
        ] {
            assert!(is_remote(&args(line)), "{line}");
        }
        for line in [
            "tmux",
            "screen",
            "vim",
            "cargo build",
            "sshd",
            "",
            "zsh",
            "docker build -t x .",
            "docker",
            "docker run -d nginx",
            "docker run -dit nginx",
            "docker run --rm alpine",
            "docker compose up --build",
            "docker compose run -d web",
            "docker ps",
            "kubectl apply -f k8s/x.yaml",
            "kubectl get pods",
            "kubectl run x --image=alpine",
            "gcloud builds submit",
            "aws s3 ls",
            "vagrant up",
            "orb start",
            "orbctl list",
            "tsh login",
            "sudo make install",
            "lxc list",
        ] {
            assert!(!is_remote(&args(line)), "{line}");
        }
        // Arguments that cannot be read: by name.
        assert!(is_remote_name("docker") && is_remote_name("ssh") && is_remote_name("kubectl"));
        assert!(!is_remote_name("make") && !is_remote_name("vim"));
    }

    fn dir(d: &str) -> Base {
        Base::Dir(Some(d.into()))
    }

    #[test]
    fn each_command_block_has_its_directory() {
        let mut b = Blocks::default();
        assert_eq!(b.base(5, None), Base::Current);
        b.sync(80, 0, |_| nyx_vt::SemanticMark::OutputStart, || (Vec::new(), 0));
        b.started(10, Some("/a".into()));
        b.ended(false);
        b.started(20, Some("/a".into()));
        b.ended(false);
        b.started(22, Some("/b".into()));
        // Output rows: the block they are in.
        assert_eq!(b.base(10, Some(true)), dir("/a"));
        assert_eq!(b.base(15, Some(true)), dir("/a"));
        assert_eq!(b.base(23, Some(true)), dir("/b"));
        assert_eq!(b.base(500, None), dir("/b"));
        // A prompt and what was typed at it: where that command ran.
        assert_eq!(b.base(19, Some(false)), dir("/a"));
        assert_eq!(b.base(21, Some(false)), dir("/b"));
        // Past the last command, or before any: the shell's directory now.
        assert_eq!(b.base(30, Some(false)), Base::Current);
        assert_eq!(b.base(3, Some(true)), Base::Current);
        // Rows gone from the scrollback take their blocks along, but not
        // the one the oldest row left is in.
        b.prune(15);
        assert_eq!(b.base(16, Some(true)), dir("/a"));
        b.prune(21);
        assert_eq!(b.base(21, Some(true)), dir("/a"));
        b.prune(25);
        assert_eq!(b.base(25, Some(true)), dir("/b"));
        assert_eq!(b.list.len(), 1);
    }

    #[test]
    fn blocks_are_bounded() {
        let mut b = Blocks::default();
        for i in 0..MAX_BLOCKS as u64 * 2 {
            b.started(i * 3, Some(format!("/{i}").into()));
        }
        assert_eq!(b.list.len(), MAX_BLOCKS);
        assert_eq!(b.base(MAX_BLOCKS as u64 * 6 - 1, Some(true)), Base::Dir(Some(format!("/{}", MAX_BLOCKS * 2 - 1).into())));
    }

    #[test]
    fn output_printed_while_a_remote_program_ran() {
        let mut b = Blocks::default();
        b.started(10, Some("/a".into()));
        b.ended(false);
        b.started(20, Some("/a".into()));
        b.saw_remote();
        assert_eq!(b.base(25, Some(true)), Base::Remote);
        b.ended(false);
        // Once it is done, a later command's output is local again.
        b.saw_remote();
        b.started(40, Some("/a".into()));
        assert_eq!(b.base(25, Some(true)), Base::Remote);
        assert_eq!(b.base(12, Some(true)), dir("/a"));
        assert_eq!(b.base(41, Some(true)), dir("/a"));
        // The prompt `ssh` was typed at is here.
        assert_eq!(b.base(19, Some(false)), dir("/a"));
    }

    #[test]
    fn a_reflow_moves_the_blocks_with_their_marks() {
        use nyx_vt::SemanticMark::{CommandEnd, OutputStart, PromptStart};
        let mut b = Blocks::default();
        b.sync(80, 0, |_| OutputStart, || (Vec::new(), 0));
        b.started(10, Some("/a".into()));
        b.ended(false);
        b.started(30, Some("/none".into()));
        b.ended(false);
        b.started(31, Some("/b".into()));
        b.ended(false);
        b.started(40, Some("/c".into()));
        // The second command printed nothing: the next prompt's mark on its
        // row. The fourth printed one row without a newline: its end there.
        b.sync(80, 0, |r| match r { 30 => PromptStart, 40 => CommandEnd(Some(0)), _ => OutputStart }, || (Vec::new(), 0));
        // Narrower: the rows are at 14, 50 and 70 now; /b's output ended
        // without a newline on 65.
        b.sync(40, 0, |_| unreachable!(), || (vec![(14, OutputStart), (50, OutputStart), (65, CommandEnd(None)), (70, CommandEnd(Some(0)))], 80));
        assert_eq!(b.base(14, Some(true)), dir("/a"));
        assert_eq!(b.base(49, Some(true)), dir("/a"));
        assert_eq!(b.base(50, Some(true)), dir("/b"));
        assert_eq!(b.base(65, Some(true)), dir("/b"));
        assert_eq!(b.base(70, Some(true)), dir("/c"));
        assert_eq!(b.base(80, None), dir("/c"));
    }

    fn marks(list: &[(u64, nyx_vt::SemanticMark)]) -> impl Fn(u64) -> nyx_vt::SemanticMark + '_ {
        move |r| list.iter().find(|(at, _)| *at == r).map_or(nyx_vt::SemanticMark::None, |m| m.1)
    }

    #[test]
    fn where_output_starts() {
        use nyx_vt::SemanticMark::{CommandEnd, InputStart, OutputStart, PromptStart};
        // Running, output since.
        assert_eq!(output_start(40, 0, false, marks(&[(9, PromptStart), (10, OutputStart)])), 10);
        // Running, nothing printed yet, its mark kept by the prompt's.
        assert_eq!(output_start(10, 0, false, marks(&[(9, PromptStart)])), 10);
        // Done in the same read: the next prompt's marks are passed first.
        assert_eq!(output_start(40, 0, true, marks(&[(9, PromptStart), (10, OutputStart), (40, PromptStart)])), 10);
        assert_eq!(
            output_start(41, 0, true, marks(&[(9, PromptStart), (10, OutputStart), (39, CommandEnd(Some(0))), (40, PromptStart), (41, InputStart)])),
            10
        );
        // Done without output: it owns no rows before the next prompt.
        assert_eq!(output_start(10, 0, true, marks(&[(9, PromptStart), (10, PromptStart)])), 10);
        // Nothing to go by.
        assert_eq!(output_start(10, 0, false, marks(&[])), 10);
    }

    #[test]
    fn rows_in_output_and_at_prompts() {
        use nyx_vt::SemanticMark::{CommandEnd, OutputStart, PromptStart};
        let list = [(9, PromptStart), (10, OutputStart), (20, CommandEnd(Some(1))), (21, PromptStart)];
        assert_eq!(in_output(15, 0, marks(&list)), Some(true));
        // The last row of output, its end on it.
        assert_eq!(in_output(20, 0, marks(&list)), Some(true));
        assert_eq!(in_output(10, 0, marks(&list)), Some(true));
        assert_eq!(in_output(9, 0, marks(&list)), Some(false));
        assert_eq!(in_output(25, 0, marks(&list)), Some(false));
        assert_eq!(in_output(5, 0, marks(&list)), None);
        assert_eq!(in_output(15, 12, marks(&list)), None);
    }

    #[test]
    fn a_path_resolves_where_its_command_ran() {
        let a = std::env::temp_dir().join(format!("nyx-paths-blocks-{}", std::process::id()));
        let mut term = nyx_vt::Terminal::new(40, 10, nyx_vt::Config::default());
        let mut blocks = Blocks::default();
        // `cargo build` in A.
        feed(&mut term, &mut blocks, &a, b"\x1b]133;A\x07$ \x1b]133;B\x07cargo build\r\n\x1b]133;C\x07");
        feed(&mut term, &mut blocks, &a, b"error at src/main.rs:12:5\r\n\x1b]133;D;101\x07");
        // `cd ../B`, all in one read.
        feed(&mut term, &mut blocks, &a, b"\x1b]133;A\x07$ \x1b]133;B\x07cd ../B\r\n\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07");
        term.advance(b"cat x");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 3)), Base::Dir(Some(a.clone())));
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(0, 3)), Base::Dir(Some(a.clone())));
        // The prompt after the `cd`: the shell's directory now.
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(4, 3)), Base::Current);
        // A full-screen program draws on the other screen.
        term.advance(b"\x1b[?1049h");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 3)), Base::Current);
    }

    fn osc(s: &str) -> String {
        format!("\x1b]133;{s}\x07")
    }

    /// A whole command at a prompt: prompt, command line, output, end.
    fn command(cmd: &str, output: &[&str]) -> String {
        let mut s = format!("{}$ {}{cmd}\r\n{}", osc("A"), osc("B"), osc("C"));
        for l in output {
            s.push_str(l);
            s.push_str("\r\n");
        }
        s.push_str(&osc("D;0"));
        s
    }

    /// `bytes` read by `term` and its command marks handled as main.rs
    /// does, the commands running in `cwd`, with a program on another
    /// machine in front if `remote`.
    fn feed_as(term: &mut nyx_vt::Terminal, blocks: &mut Blocks, cwd: &Path, remote: bool, bytes: &[u8]) {
        term.advance(bytes);
        let events: Vec<nyx_vt::Event> = term.drain_events().collect();
        let last_finish = events.iter().rposition(|e| matches!(e, nyx_vt::Event::CommandFinished { .. }));
        for (i, event) in events.into_iter().enumerate() {
            match event {
                nyx_vt::Event::CommandStarted { abs_row } => {
                    if remote {
                        blocks.saw_remote();
                    }
                    command_started(blocks, term, Some(cwd.into()), abs_row, last_finish.is_some_and(|f| f > i));
                    if remote {
                        blocks.saw_remote();
                    }
                }
                nyx_vt::Event::CommandFinished { .. } => blocks.ended(remote),
                _ => {}
            }
        }
    }

    fn feed(term: &mut nyx_vt::Terminal, blocks: &mut Blocks, cwd: &Path, bytes: &[u8]) {
        feed_as(term, blocks, cwd, false, bytes);
    }

    fn text_at(term: &nyx_vt::Terminal, line: i32) -> String {
        let row: String = term.line_chars(nyx_vt::Point::new(line, 0)).unwrap().0.iter().map(|c| c.0).collect();
        row.trim_end().to_string()
    }

    #[test]
    fn a_reflow_keeps_the_rows_of_a_block_whose_start_scrolled_away() {
        let cfg = nyx_vt::Config { scrollback: 10, ..Default::default() };
        let mut term = nyx_vt::Terminal::new(20, 5, cfg);
        let mut blocks = Blocks::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        // `make` in /a prints 30 lines: its first rows leave the scrollback.
        feed(&mut term, &mut blocks, a, format!("{}$ {}make\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
        for i in 0..30 {
            feed(&mut term, &mut blocks, a, format!("src/f{i}.rs\r\n").as_bytes());
        }
        feed(&mut term, &mut blocks, a, osc("D;0").as_bytes());
        // `ls` in /b.
        feed(&mut term, &mut blocks, b, format!("{}$ {}ls\r\n{}x\r\n", osc("A"), osc("B"), osc("C")).as_bytes());
        let top = nyx_vt::Point::new(-(term.history_len() as i32), 0);
        assert_eq!(base_at(&mut blocks, &term, top), dir("/a"), "before the resize");
        // Narrower: the text reflows.
        term.resize(16, 5);
        let top = nyx_vt::Point::new(-(term.history_len() as i32), 0);
        assert!(text_at(&term, top.line).starts_with("src/f"), "the top row is still make's output");
        assert_eq!(base_at(&mut blocks, &term, top), dir("/a"), "after the resize");
        let last = nyx_vt::Point::new(term.cursor().line as i32 - 1, 0);
        assert_eq!(text_at(&term, last.line), "x");
        assert_eq!(base_at(&mut blocks, &term, last), dir("/b"));
    }

    #[test]
    fn blocks_opened_by_a_remote_shell_inside_ssh_are_remote() {
        let mut b = Blocks::default();
        b.started(10, Some("/a".into())); // ssh host
        b.saw_remote();
        b.started(12, Some("/a".into())); // the remote shell's `ls`: 133;C
        b.ended(true); // its 133;D, ssh still in front
        b.started(16, Some("/a".into())); // another remote command
        b.ended(true);
        b.ended(false); // ssh exits: the local shell's 133;D
        b.started(30, Some("/a".into()));
        b.ended(false);
        assert_eq!(b.base(11, Some(true)), Base::Remote);
        assert_eq!(b.base(14, Some(true)), Base::Remote, "the remote ls output");
        assert_eq!(b.base(17, Some(true)), Base::Remote);
        assert_eq!(b.base(31, Some(true)), dir("/a"), "local again");
    }

    #[test]
    fn remote_shell_integration_through_ssh_on_a_terminal() {
        let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
        let mut blocks = Blocks::default();
        let a = Path::new("/a");
        feed_as(&mut term, &mut blocks, a, true, format!("{}$ {}ssh host\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
        feed_as(&mut term, &mut blocks, a, true, b"Welcome\r\n");
        // The remote shell: prompt, `ls`, its output and end, all in one
        // read; a prompt mark with an end before any command, as some
        // integrations send.
        feed_as(&mut term, &mut blocks, a, true, format!("{}{}", osc("D"), command("ls", &["src/main.rs"])).as_bytes());
        feed_as(&mut term, &mut blocks, a, true, format!("{}$ {}exit\r\n{}logout\r\n", osc("A"), osc("B"), osc("C")).as_bytes());
        // ssh is done: the local shell's end and prompt, then `ls` here.
        feed(&mut term, &mut blocks, a, format!("{}{}", osc("D;0"), command("ls", &["main.rs"])).as_bytes());
        assert_eq!(text_at(&term, 3), "src/main.rs");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(3, 0)), Base::Remote);
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(5, 0)), Base::Remote, "logout");
        assert_eq!(text_at(&term, 7), "main.rs");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(7, 0)), dir("/a"));
    }

    #[test]
    fn two_commands_in_one_read_each_start_on_their_own_row() {
        let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
        let mut blocks = Blocks::default();
        // `pwd` in /old, its start read before its end came.
        feed(&mut term, &mut blocks, Path::new("/old"), format!("{}$ {}pwd\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
        feed(&mut term, &mut blocks, Path::new("/old"), format!("/old\r\n{}", osc("D;0")).as_bytes());
        // One read: `make` (in /new) and `ls`, both done, then the prompt.
        let batch = format!("{}{}{}$ {}", command("make", &["src/a.rs:1: error"]), command("ls", &["b.rs"]), osc("A"), osc("B"));
        feed(&mut term, &mut blocks, Path::new("/new"), batch.as_bytes());
        assert_eq!(text_at(&term, 3), "src/a.rs:1: error");
        let starts: Vec<u64> = blocks.list.iter().map(|b| b.start).collect();
        assert_eq!(starts, [1, 3, 5], "block starts");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(3, 0)), dir("/new"));
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/old"));
    }

    #[test]
    fn the_last_output_row_without_a_newline_is_in_its_commands_dir() {
        let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
        let mut blocks = Blocks::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        feed(&mut term, &mut blocks, a, format!("{}$ {}cat notes\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
        feed(&mut term, &mut blocks, a, format!("first line\r\nsee src/a.rs{}", osc("D;0")).as_bytes());
        // zsh's PROMPT_SP moves to a new row; then `cd /b`.
        feed(&mut term, &mut blocks, b, format!("\r\n{}$ {}cd /b\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
        feed(&mut term, &mut blocks, b, osc("D;0").as_bytes());
        feed(&mut term, &mut blocks, b, format!("{}$ {}", osc("A"), osc("B")).as_bytes());
        assert_eq!(text_at(&term, 2), "see src/a.rs");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/a"), "first output row");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 0)), dir("/a"), "last output row");
    }

    #[test]
    fn one_line_of_output_without_a_newline() {
        let mut term = nyx_vt::Terminal::new(40, 30, nyx_vt::Config::default());
        let mut blocks = Blocks::default();
        let (a, b) = (Path::new("/a"), Path::new("/b"));
        feed(&mut term, &mut blocks, a, format!("{}$ {}printf x\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
        feed(&mut term, &mut blocks, a, format!("src/a.rs:3{}", osc("D;0")).as_bytes());
        feed(&mut term, &mut blocks, b, format!("\r\n{}$ {}cd /b\r\n{}", osc("A"), osc("B"), osc("C")).as_bytes());
        feed(&mut term, &mut blocks, b, osc("D;0").as_bytes());
        feed(&mut term, &mut blocks, b, format!("{}$ {}", osc("A"), osc("B")).as_bytes());
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/a"));
        // Still after a reflow.
        term.resize(30, 30);
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(1, 0)), dir("/a"));
    }

    /// main.rs keeps a waiting ⌘-click as its absolute row: output that
    /// comes while the answer is awaited (a build still printing) moves
    /// the text, and the screen point would name another row.
    #[test]
    fn a_waiting_click_keeps_its_row_by_absolute_line() {
        let root = std::env::temp_dir().join(format!("nyx-paths-wait-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.rs"), "").unwrap();
        std::fs::write(root.join("b.rs"), "").unwrap();
        let mut term = nyx_vt::Terminal::new(20, 3, nyx_vt::Config::default());
        term.advance(b"x\r\ny\r\nerror a.rs:1");
        // Clicked on `a.rs` at screen row 2 (display offset 0).
        let clicked = nyx_vt::Point::new(2, 7);
        let abs = term.abs_line(clicked.line);
        // Meanwhile the build prints one more line.
        term.advance(b"\r\nerror b.rs:2");
        let mut p = Prober::new(|| {});
        let mut wait = |point: nyx_vt::Point| {
            for _ in 0..400 {
                if let Some(found) = link_at(&mut p, &term, point, Some(&root)) {
                    return Some(found.0.path);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            None
        };
        let by_abs = wait(nyx_vt::Point::new(term.line_of_abs(abs), 7));
        let by_screen = wait(clicked);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(by_abs, Some(root.join("a.rs")), "the clicked row, by its absolute line");
        assert_eq!(by_screen, Some(root.join("b.rs")), "the screen point names the row below now");
    }

    #[test]
    fn names_glued_to_text_and_lines_written_after() {
        let has = |text: &str, at: usize, want: &str| candidates(&chars(text), at).iter().any(|c| c.path == want);
        // `grep -r`, `git grep` and `rg` without line numbers; the whole
        // word first.
        assert!(has("src/main.rs:fn main() {", 2, "src/main.rs"), "grep -r");
        assert_eq!(
            at("src/main.rs:fn main() {", "  ^"),
            [one("src/main.rs:fn", None, None, "src/main.rs:fn"), one("src/main.rs", None, None, "src/main.rs")]
        );
        assert!(has("FAILED tests/test_a.py::test_one - assert 1 == 2", 9, "tests/test_a.py"), "pytest");
        // On the text after the colon: not the name.
        assert!(!has("src/main.rs:fn main() {", 13, "src/main.rs"));
        // Not the scheme of a URL.
        assert!(at("https://example.com/a", " ^").is_empty());
        // `file://` URLs, with a line and column (Kotlin, Gradle, Vitest).
        assert_eq!(
            at("e: file:///Users/u/p/Main.kt:12:5 Unresolved", "         ^")[1],
            one("/Users/u/p/Main.kt", Some(12), Some(5), "file:///Users/u/p/Main.kt:12:5")
        );
        assert_eq!(at("see file://localhost/a%20b/c.txt", "     ^"), [one("/a b/c.txt", None, None, "file://localhost/a%20b/c.txt")]);
        // Kotlin's old `path: (12, 5)`.
        assert_eq!(at("e: /p/Main.kt: (12, 5): error", "   ^"), [one("/p/Main.kt", Some(12), Some(5), "/p/Main.kt: (12, 5)")]);
        // webpack.
        assert_eq!(at("ERROR in ./src/index.js 12:5-18", "         ^"), [one("./src/index.js", Some(12), Some(5), "./src/index.js 12:5")]);
        assert_eq!(at("Dec 20 18:44 main", "^"), [one("Dec", None, None, "Dec")]);
        // Perl, ShellCheck, bash.
        assert_eq!(at("Died at script.pl line 12.", "        ^"), [one("script.pl", Some(12), None, "script.pl line 12")]);
        assert_eq!(at("In x.sh line 3:", "   ^"), [one("x.sh", Some(3), None, "x.sh line 3")]);
        assert_eq!(at("./x.sh: line 7: foo: command not found", "^"), [one("./x.sh", Some(7), None, "./x.sh: line 7")]);
    }

    #[test]
    fn tool_output_corpus() {
        type Case<'a> = (&'a str, &'a str, &'a str, Option<usize>, Option<usize>);
        let cases: &[Case] = &[
            ("rustc", "  --> src/main.rs:12:5", "src/main.rs", Some(12), Some(5)),
            ("gcc", "src/foo.c:12:5: error: expected ';' before 'return'", "src/foo.c", Some(12), Some(5)),
            ("gcc-incl", "In file included from include/a.h:3,", "include/a.h", Some(3), None),
            ("tsc", "src/app.ts(12,5): error TS2304: Cannot find name 'x'.", "src/app.ts", Some(12), Some(5)),
            ("tsc-pretty", "src/app.ts:12:5 - error TS2304", "src/app.ts", Some(12), Some(5)),
            ("eslint", "/home/u/p/src/app.js", "/home/u/p/src/app.js", None, None),
            ("pytest", "tests/test_a.py:12: AssertionError", "tests/test_a.py", Some(12), None),
            ("go", "./main.go:12:5: undefined: x", "./main.go", Some(12), Some(5)),
            ("gotest", "    main_test.go:12: expected 1", "main_test.go", Some(12), None),
            ("java", "\tat com.example.Foo.bar(Foo.java:12)", "Foo.java", Some(12), None),
            ("javac", "src/main/java/Foo.java:12: error: cannot find symbol", "src/main/java/Foo.java", Some(12), None),
            ("ruby", "app/models/user.rb:12:in `save': boom", "app/models/user.rb", Some(12), None),
            ("rspec", "rspec ./spec/user_spec.rb:12 # User saves", "./spec/user_spec.rb", Some(12), None),
            ("rg", "src/main.rs:12:fn main() {", "src/main.rs", Some(12), None),
            ("rg-col", "src/main.rs:12:5:fn main() {", "src/main.rs", Some(12), Some(5)),
            ("git", "\tmodified:   src/main.rs", "src/main.rs", None, None),
            ("git-stat", " src/main.rs | 12 ++++--", "src/main.rs", None, None),
            ("ls", "-rw-r--r--  1 u  staff  12 Dec 20 18:44 main.rs", "main.rs", None, None),
            ("make", "make: *** [Makefile:12: all] Error 1", "Makefile", Some(12), None),
            ("make-dir", "make[1]: Entering directory '/home/u/p/sub'", "/home/u/p/sub", None, None),
            ("cmake", "CMake Error at CMakeLists.txt:12 (add_executable):", "CMakeLists.txt", Some(12), None),
            ("jest", "    at Object.<anonymous> (src/app.test.js:12:5)", "src/app.test.js", Some(12), Some(5)),
            ("mocha", "      at Context.<anonymous> (test/a.spec.js:12:5)", "test/a.spec.js", Some(12), Some(5)),
            ("phpunit", "/home/u/p/tests/FooTest.php:12", "/home/u/p/tests/FooTest.php", Some(12), None),
            ("swift", "/Users/u/p/Sources/App/main.swift:12:5: error: x", "/Users/u/p/Sources/App/main.swift", Some(12), Some(5)),
            ("dotnet", "Program.cs(12,5): error CS0103: x [/Users/u/p/App.csproj]", "Program.cs", Some(12), Some(5)),
            ("python", "  File \"/Users/u/p/app.py\", line 12, in <module>", "/Users/u/p/app.py", Some(12), None),
            ("lua", "lua: main.lua:12: attempt to call a nil value", "main.lua", Some(12), None),
            ("elixir", "    (app 0.1.0) lib/app.ex:12: App.f/0", "lib/app.ex", Some(12), None),
            ("zig", "src/main.zig:12:5: error: use of undeclared identifier", "src/main.zig", Some(12), Some(5)),
            ("grep-r", "src/main.rs:fn main() {", "src/main.rs", None, None),
            ("pytest-id", "tests/test_a.py::test_one PASSED", "tests/test_a.py", None, None),
            ("kotlin", "e: file:///Users/u/p/Main.kt:12:5 Unresolved reference", "/Users/u/p/Main.kt", Some(12), Some(5)),
            ("kotlin-old", "e: /Users/u/p/Main.kt: (12, 5): Unresolved reference", "/Users/u/p/Main.kt", Some(12), Some(5)),
            ("webpack", "ERROR in ./src/index.js 12:5-18", "./src/index.js", Some(12), Some(5)),
            ("perl", "Died at script.pl line 12.", "script.pl", Some(12), None),
            ("shellcheck", "In deploy.sh line 3:", "deploy.sh", Some(3), None),
            ("bash", "./deploy.sh: line 3: foo: command not found", "./deploy.sh", Some(3), None),
        ];
        for &(tool, text, path, line, col) in cases {
            let t = chars(text);
            let found = (0..t.len()).any(|at| candidates(&t, at).iter().any(|c| c.path == path && c.line == line && c.col == col));
            assert!(found, "{tool}: {text:?} never gives {path} {line:?} {col:?}");
            check(&t);
        }
    }
}
