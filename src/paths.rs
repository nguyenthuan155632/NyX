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
    } else if let Some((i, line, col, len)) = glued_location(word, |i| escaped(start + i))
        && at < start + i + len
    {
        // `grep -n` and `rg -n`: the matched text straight after the line
        // (and column); Ruby's `from x.rb:12:in 'm'`.
        out.push(Candidate { path: unescape(word), line: None, col: None, range: start..stop });
        out.push(Candidate { path: unescape(&word[..i]), line: Some(line), col, range: start..start + i + len });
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
/// and the volume it waits on is not asked about again until it answers.
const HUNG: Duration = Duration::from_secs(3);

/// Most hung lookups let be; past it no more are started.
const MAX_HUNG: usize = 8;

/// The mount point a path is on and whether it is local.
type MountOf = Arc<dyn Fn(&Path) -> Option<(PathBuf, bool)> + Send + Sync>;
/// What is at a path, asked of the file system.
type Stat = Arc<dyn Fn(&Path) -> Kind + Send + Sync>;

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
    /// Mount points a lookup hangs on.
    hung_mounts: Vec<PathBuf>,
}

struct Running {
    started: Instant,
    /// The mount point of the path it asks about.
    mount: Option<PathBuf>,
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
                if let Some(m) = &r.mount
                    && !self.hung_mounts.contains(m)
                {
                    self.hung_mounts.push(m.clone());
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
            && let Some(m) = r.mount
        {
            self.hung_mounts.retain(|h| *h != m);
        }
    }
}

/// Whether paths exist, asked on threads of their own: the answer for a
/// line under the pointer comes back as `wake` is called, and is kept
/// while the pointer stays on that line (with the same directory), so
/// moving over it asks nothing more. Paths on volumes that are not local
/// are not asked about: a stat there can block for good.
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
    stat: Stat,
    hung_after: Duration,
}

fn stat(path: &Path) -> Kind {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => Kind::Dir,
        Ok(_) => Kind::File,
        Err(_) => Kind::Missing,
    }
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
            stat: Arc::new(stat),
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
    /// too (`git diff` names files from there).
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
        {
            let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            'candidates: for c in candidates(text, at) {
                let mut paths: Vec<PathBuf> = resolve(&c.path, cwd, self.home.as_deref()).into_iter().collect();
                let relative = !c.path.starts_with('~') && Path::new(&c.path).is_relative();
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
            lookups.running.insert(id, Running { started: now, mount: None, hung: false });
            id
        };
        self.asked.extend(paths.iter().cloned());
        self.asked_root |= root_of.is_some();
        let (known, lookups, wake, generation) = (self.known.clone(), self.lookups.clone(), self.wake.clone(), self.generation);
        let (mount_of, stat) = (self.mount_of.clone(), self.stat.clone());
        let spawned = std::thread::Builder::new().name("nyx-paths".into()).spawn(move || {
            // What is at `path`, unless it is on a volume that is not
            // local or that a lookup hangs on.
            let look = |path: &Path| -> Kind {
                let mount = mount_of(path);
                {
                    let mut l = lookups.lock().unwrap_or_else(|e| e.into_inner());
                    let at = mount.as_ref().map(|(at, _)| at.clone());
                    if at.as_ref().is_some_and(|at| l.hung_mounts.contains(at)) {
                        return Kind::Missing;
                    }
                    if let Some(r) = l.running.get_mut(&id) {
                        r.mount = at;
                    }
                }
                if mount.is_some_and(|(_, local)| !local) {
                    return Kind::Missing;
                }
                stat(path)
            };
            if let Some(dir) = root_of {
                let root = dir.ancestors().find(|d| look(&d.join(".git")) != Kind::Missing).map(Path::to_path_buf);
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

/// Programs whose output comes from another machine (or container): the
/// paths in it are not on this disk.
pub fn is_remote(process: &str) -> bool {
    let name = process.rsplit('/').next().unwrap_or(process);
    matches!(
        name,
        "ssh" | "autossh" | "mosh" | "mosh-client" | "et" | "telnet" | "docker" | "kubectl" | "podman" | "nsenter"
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
}

#[derive(Clone, Debug, PartialEq)]
struct Block {
    start: u64,
    cwd: Option<PathBuf>,
    open: bool,
    /// A program on another machine ran in the foreground meanwhile.
    remote: bool,
    /// The shell's output mark is still on the start row.
    marked: bool,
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
    /// rows brought up to date with `sync` first).
    pub fn started(&mut self, start: u64, cwd: Option<PathBuf>) {
        if let Some(last) = self.list.back_mut() {
            last.open = false;
        }
        let start = start.max(self.list.back().map_or(0, |b| b.start));
        self.list.push_back(Block { start, cwd, open: true, remote: false, marked: true });
        if self.list.len() > MAX_BLOCKS {
            self.list.pop_front();
        }
    }

    pub fn finished(&mut self) {
        if let Some(last) = self.list.back_mut() {
            last.open = false;
        }
    }

    /// A program on another machine runs in the foreground now.
    pub fn saw_remote(&mut self) {
        if let Some(last) = self.list.back_mut().filter(|b| b.open) {
            last.remote = true;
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
    /// rows with an output mark `is_output` tells; `outputs` gives them all
    /// (ascending) and the cursor's row. After a reflow the rows have
    /// moved: each block whose mark was still there takes the marks in turn
    /// from the last; a block without output keeps no rows.
    pub fn sync(&mut self, cols: usize, is_output: impl Fn(u64) -> bool, outputs: impl FnOnce() -> (Vec<u64>, u64)) {
        if self.list.is_empty() {
            self.cols = cols;
            return;
        }
        if cols == self.cols {
            for b in &mut self.list {
                b.marked = is_output(b.start);
            }
            return;
        }
        self.cols = cols;
        let (mut marks, mut next) = outputs();
        for b in self.list.iter_mut().rev() {
            b.start = if b.marked { marks.pop().unwrap_or(0).min(next) } else { next };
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
/// or above it (`mark_at` reads them) starts output. `None` when there is
/// no mark within `MAX_SCAN` rows, or above `oldest`.
pub fn in_output(row: u64, oldest: u64, mark_at: impl Fn(u64) -> nyx_vt::SemanticMark) -> Option<bool> {
    use nyx_vt::SemanticMark as M;
    let low = oldest.max(row.saturating_sub(MAX_SCAN));
    (low..=row).rev().find_map(|r| match mark_at(r) {
        M::None => None,
        M::OutputStart => Some(true),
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
    blocks.prune(oldest_row(term));
    blocks.sync(
        term.cols(),
        |abs| mark_on(term, abs) == nyx_vt::SemanticMark::OutputStart,
        || {
            let marks = term.semantic_marks();
            let outputs = marks
                .into_iter()
                .filter(|(_, m)| *m == nyx_vt::SemanticMark::OutputStart)
                .map(|(line, _)| term.abs_line(line))
                .collect();
            (outputs, term.abs_line(term.cursor().line as i32))
        },
    );
}

/// A command started in `term`, in `cwd`, and has ended since if
/// `finished`: where its output starts is remembered. Programs on the
/// alternate screen leave no output in the scrollback.
pub fn command_started(blocks: &mut Blocks, term: &nyx_vt::Terminal, cwd: Option<PathBuf>, finished: bool) {
    if term.mode().contains(nyx_vt::TermMode::ALT_SCREEN) {
        return;
    }
    sync_blocks(blocks, term);
    let cursor = term.abs_line(term.cursor().line as i32);
    let start = output_start(cursor, oldest_row(term), finished, |abs| mark_on(term, abs));
    blocks.started(start, cwd);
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
        p.stat = Arc::new(move |path: &Path| {
            asked.lock().unwrap().push(path.to_path_buf());
            if path.starts_with("/hang") {
                std::thread::sleep(Duration::from_secs(3600));
            }
            if path == Path::new("/w/a.rs") { Kind::File } else { Kind::Missing }
        });
        p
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
        assert_eq!(settle(&mut p, &woke, "src.rs", 0, &sub).unwrap().path, root.join("src.rs"));
        // In the directory first.
        assert_eq!(settle(&mut p, &woke, "x.rs:3", 0, &sub).unwrap().path, sub.join("x.rs"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn remote_programs() {
        for name in ["ssh", "mosh-client", "mosh", "et", "telnet", "docker", "kubectl", "podman", "nsenter", "/usr/bin/ssh"] {
            assert!(is_remote(name), "{name}");
        }
        for name in ["tmux", "screen", "vim", "cargo", "sshd", "", "zsh"] {
            assert!(!is_remote(name), "{name}");
        }
    }

    fn dir(d: &str) -> Base {
        Base::Dir(Some(d.into()))
    }

    #[test]
    fn each_command_block_has_its_directory() {
        let mut b = Blocks::default();
        assert_eq!(b.base(5, None), Base::Current);
        b.sync(80, |_| true, || (Vec::new(), 0));
        b.started(10, Some("/a".into()));
        b.finished();
        b.started(20, Some("/a".into()));
        b.finished();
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
        b.finished();
        b.started(20, Some("/a".into()));
        b.saw_remote();
        assert_eq!(b.base(25, Some(true)), Base::Remote);
        b.finished();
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
        let mut b = Blocks::default();
        b.sync(80, |_| true, || (Vec::new(), 0));
        b.started(10, Some("/a".into()));
        b.finished();
        b.started(30, Some("/none".into()));
        b.finished();
        b.started(31, Some("/b".into()));
        // The second command printed nothing: no mark on its row.
        b.sync(80, |r| r != 30, || (Vec::new(), 0));
        // Narrower: the rows are at 14 and 50 now.
        b.sync(40, |_| unreachable!(), || (vec![14, 50], 60));
        assert_eq!(b.base(14, Some(true)), dir("/a"));
        assert_eq!(b.base(49, Some(true)), dir("/a"));
        assert_eq!(b.base(50, Some(true)), dir("/b"));
        assert_eq!(b.base(60, None), dir("/b"));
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
        term.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07cargo build\r\n\x1b]133;C\x07");
        command_started(&mut blocks, &term, Some(a.clone()), false);
        term.advance(b"error at src/main.rs:12:5\r\n\x1b]133;D;101\x07");
        blocks.finished();
        // `cd ../B`, all in one read.
        term.advance(b"\x1b]133;A\x07$ \x1b]133;B\x07cd ../B\r\n\x1b]133;C\x07\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07");
        command_started(&mut blocks, &term, Some(a.clone()), true);
        blocks.finished();
        term.advance(b"cat x");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 3)), Base::Dir(Some(a.clone())));
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(0, 3)), Base::Dir(Some(a.clone())));
        // The prompt after the `cd`: the shell's directory now.
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(4, 3)), Base::Current);
        // A full-screen program draws on the other screen.
        term.advance(b"\x1b[?1049h");
        assert_eq!(base_at(&mut blocks, &term, nyx_vt::Point::new(2, 3)), Base::Current);
    }
}
