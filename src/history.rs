//! The command history palette (⌘⇧H): the shell's past commands, newest
//! first, narrowed by typing and put at the prompt with Return.
//!
//! The history file is read on a background thread each time the palette
//! opens: zsh's (plain or extended, with its "metafied" bytes), bash's
//! (with or without `#<epoch>` lines) or fish's. Only the last `TAIL`
//! bytes of a large file are read, from the first whole record in them,
//! and only the newest `MAX_ENTRIES` commands are kept. A command run
//! again shows once, where it was run last. Typing keeps that order: every
//! word typed must occur in the command, ignoring case.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Most bytes read from the end of the history file.
pub const TAIL: u64 = 8 << 20;
/// Most commands kept, the newest.
pub const MAX_ENTRIES: usize = 20_000;
/// Longest a command is shown in a row, in characters; the row cuts it
/// shorter anyway.
const SHOWN_CHARS: usize = 400;

/// A command from the history, and when it was run (seconds since the
/// epoch) when the file says.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub command: String,
    pub time: Option<u64>,
}

/// The format of a history file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shell {
    Zsh,
    Bash,
    Fish,
}

impl Shell {
    /// The shell a program is, by its file name (`/bin/zsh`, `-zsh`).
    pub fn of(program: &OsStr) -> Option<Shell> {
        let name = Path::new(program).file_name()?.to_str()?.trim_start_matches('-');
        match name {
            "zsh" => Some(Shell::Zsh),
            "bash" => Some(Shell::Bash),
            "fish" => Some(Shell::Fish),
            _ => None,
        }
    }
}

/// What decides where the history is: NyX's environment and the shell
/// it runs.
#[derive(Clone, Debug, Default)]
pub struct Env {
    /// `$HISTFILE`.
    pub histfile: Option<PathBuf>,
    /// The shell program: the configured one, else `$SHELL`.
    pub shell: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// `$ZDOTDIR` and `$XDG_DATA_HOME`.
    pub zdotdir: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
}

impl Env {
    /// This process's environment; `configured` is the program of the
    /// `shell` setting, used when it is a shell NyX knows.
    pub fn current(configured: Option<&OsStr>) -> Env {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let configured = configured.filter(|p| Shell::of(p).is_some()).map(PathBuf::from);
        Env {
            histfile: var("HISTFILE"),
            shell: configured.or_else(|| var("SHELL")),
            home: dirs::home_dir(),
            zdotdir: var("ZDOTDIR"),
            xdg_data_home: var("XDG_DATA_HOME"),
        }
    }
}

/// The history file and its format; `None` for a shell NyX does not know
/// without `$HISTFILE`.
pub fn source(env: &Env) -> Option<(Shell, PathBuf)> {
    let shell = env.shell.as_deref().and_then(|s| Shell::of(s.as_os_str()));
    let home = env.home.clone().unwrap_or_default();
    // fish has no `$HISTFILE`.
    if let Some(file) = env.histfile.clone().filter(|_| shell != Some(Shell::Fish)) {
        let shell = shell.unwrap_or_else(|| guess(&file));
        return Some((shell, file));
    }
    let path = match shell? {
        Shell::Zsh => env.zdotdir.clone().unwrap_or(home).join(".zsh_history"),
        Shell::Bash => home.join(".bash_history"),
        Shell::Fish => env.xdg_data_home.clone().unwrap_or_else(|| home.join(".local/share")).join("fish/fish_history"),
    };
    Some((shell?, path))
}

/// The format of a `$HISTFILE` when the shell is not known: by its name.
fn guess(file: &Path) -> Shell {
    let name = file.file_name().and_then(OsStr::to_str).unwrap_or("");
    if name.contains("zsh") {
        Shell::Zsh
    } else if name.contains("fish") {
        Shell::Fish
    } else {
        Shell::Bash
    }
}

/// The last `cap` bytes of `path`, from the first record that starts in
/// them; the whole file when it is smaller.
pub fn read_tail(path: &Path, shell: Shell, cap: u64) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len <= cap {
        let mut bytes = Vec::with_capacity(len as usize);
        file.read_to_end(&mut bytes)?;
        return Ok(bytes);
    }
    file.seek(SeekFrom::Start(len - cap))?;
    let mut bytes = Vec::with_capacity(cap as usize);
    file.take(cap).read_to_end(&mut bytes)?;
    let start = record_start(&bytes, shell);
    bytes.drain(..start);
    Ok(bytes)
}

/// Where the first whole record starts in `bytes`, which begin somewhere
/// inside a history file: after the line cut, and after the lines that
/// continue a record begun before.
fn record_start(bytes: &[u8], shell: Shell) -> usize {
    let mut lines = line_starts(bytes);
    // The first line is cut, unless the cut fell just after a new line;
    // nothing says which, so it goes.
    lines.next();
    match shell {
        // A line after one that ends in a backslash continues it.
        Shell::Zsh => lines.find(|&at| bytes[..at].strip_suffix(b"\n").is_none_or(|b| !b.ends_with(b"\\"))),
        // With timestamps a record starts at one; without, at any line.
        Shell::Bash => {
            let timed = |at: usize| stamp(line_at(bytes, at)).is_some();
            let starts: Vec<usize> = line_starts(bytes).skip(1).collect();
            starts.iter().copied().find(|&at| timed(at)).or(starts.first().copied())
        }
        Shell::Fish => lines.find(|&at| line_at(bytes, at).starts_with(b"- cmd:")),
    }
    .unwrap_or(bytes.len())
}

/// Offsets where the lines of `bytes` start.
fn line_starts(bytes: &[u8]) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(0).chain(bytes.iter().enumerate().filter(|&(_, &b)| b == b'\n').map(|(i, _)| i + 1)).filter(move |&at| at < bytes.len())
}

/// The line that starts at `at`, without its new line.
fn line_at(bytes: &[u8], at: usize) -> &[u8] {
    let rest = &bytes[at..];
    &rest[..rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len())]
}

/// The commands in a history file's bytes, in file order.
pub fn parse(bytes: &[u8], shell: Shell) -> Vec<Entry> {
    match shell {
        Shell::Zsh => parse_zsh(bytes),
        Shell::Bash => parse_bash(bytes),
        Shell::Fish => parse_fish(bytes),
    }
}

/// zsh writes bytes 0x83 to 0xA2 (and NUL) as 0x83 followed by the byte
/// XOR 0x20, so they never look like its own tokens.
fn unmetafy(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut it = bytes.iter();
    while let Some(&b) = it.next() {
        if b == 0x83 {
            if let Some(&next) = it.next() {
                out.push(next ^ 0x20);
            }
        } else {
            out.push(b);
        }
    }
    out
}

/// zsh: a command per line, or `: <start>:<elapsed>;<command>` with
/// EXTENDED_HISTORY. A line ending in a backslash goes on in the next
/// one: the command has a new line there.
fn parse_zsh(bytes: &[u8]) -> Vec<Entry> {
    let bytes = unmetafy(bytes);
    let mut out = Vec::new();
    let mut record: Vec<u8> = Vec::new();
    let mut open = false;
    for line in bytes.split(|&b| b == b'\n') {
        if let Some(head) = line.strip_suffix(b"\\") {
            record.extend_from_slice(head);
            record.push(b'\n');
            open = true;
            continue;
        }
        record.extend_from_slice(line);
        let (time, command) = extended(&record).unwrap_or((None, &record));
        push(&mut out, String::from_utf8_lossy(command).into_owned(), time);
        record.clear();
        open = false;
    }
    if open {
        let (time, command) = extended(&record).unwrap_or((None, &record));
        push(&mut out, String::from_utf8_lossy(command).into_owned(), time);
    }
    out
}

/// The start time and the command of an extended zsh record.
fn extended(record: &[u8]) -> Option<(Option<u64>, &[u8])> {
    let rest = record.strip_prefix(b": ")?;
    let colon = rest.iter().position(|&b| b == b':')?;
    let start = digits(&rest[..colon])?;
    let rest = &rest[colon + 1..];
    let semi = rest.iter().position(|&b| b == b';')?;
    digits(&rest[..semi])?;
    Some((Some(start), &rest[semi + 1..]))
}

fn digits(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

/// The time of a bash `#<epoch>` line.
fn stamp(line: &[u8]) -> Option<u64> {
    digits(line.strip_prefix(b"#")?.strip_suffix(b"\r").unwrap_or(&line[1..]))
}

/// bash: a command per line. With HISTTIMEFORMAT each command follows a
/// `#<epoch>` line, and takes every line up to the next one (a command
/// saved on several lines).
fn parse_bash(bytes: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut time: Option<u64> = None;
    let mut lines: Vec<&[u8]> = Vec::new();
    let flush = |out: &mut Vec<Entry>, time: Option<u64>, lines: &mut Vec<&[u8]>| {
        if !lines.is_empty() {
            push(out, String::from_utf8_lossy(&lines.join(&b'\n')).into_owned(), time);
            lines.clear();
        }
    };
    for line in bytes.split(|&b| b == b'\n') {
        if let Some(t) = stamp(line) {
            flush(&mut out, time, &mut lines);
            time = Some(t);
        } else if time.is_some() {
            lines.push(line);
        } else {
            push(&mut out, String::from_utf8_lossy(line).into_owned(), None);
        }
    }
    flush(&mut out, time, &mut lines);
    out
}

/// fish: `- cmd: <command>` records, with `  when: <epoch>` under them.
/// The command escapes a backslash as `\\` and a new line as `\n`.
fn parse_fish(bytes: &[u8]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut open = false;
    for line in bytes.split(|&b| b == b'\n') {
        if let Some(cmd) = line.strip_prefix(b"- cmd:") {
            let cmd = cmd.strip_prefix(b" ").unwrap_or(cmd);
            out.push(Entry { command: fish_unescape(&String::from_utf8_lossy(cmd)), time: None });
            open = true;
        } else if let Some(when) = line.strip_prefix(b"  when:")
            && open
            && let Some(last) = out.last_mut()
        {
            last.time = digits(when.trim_ascii());
        } else if !line.starts_with(b" ") {
            open = false;
        }
    }
    out.retain(|e| !e.command.trim().is_empty());
    for e in &mut out {
        e.command = e.command.trim().to_string();
    }
    out
}

fn fish_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Adds a command, without the blank around it; a blank one is dropped.
fn push(out: &mut Vec<Entry>, command: String, time: Option<u64>) {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return;
    }
    let command = if trimmed.len() == command.len() { command } else { trimmed.to_string() };
    out.push(Entry { command, time });
}

/// Newest first: by time, a command without one as new as the last one
/// before it in the file (the oldest when there is none), and later in
/// the file before earlier at the same time. A command run again keeps
/// only its newest place, blank ones go, and at most `limit` are kept.
pub fn order(entries: Vec<Entry>, limit: usize) -> Vec<Entry> {
    let mut last = 0;
    let mut keyed: Vec<(u64, Entry)> = entries
        .into_iter()
        .map(|e| {
            last = e.time.unwrap_or(last);
            (last, e)
        })
        .collect();
    keyed.reverse();
    // Stable: equal times keep the reversed file order.
    keyed.sort_by_key(|k| std::cmp::Reverse(k.0));
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (_, e) in keyed {
        if out.len() >= limit {
            break;
        }
        if e.command.trim().is_empty() || seen.contains(&e.command) {
            continue;
        }
        seen.insert(e.command.clone());
        out.push(e);
    }
    out
}

/// A character in lowercase, when that is one character (as the finder
/// folds case).
fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

fn fold_str(text: &str) -> String {
    text.chars().map(fold).collect()
}

/// The words of a query, folded; every one must occur.
pub fn terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(fold_str).collect()
}

/// The byte ranges of `command` where `terms` occur, sorted and merged;
/// `None` when one of them does not. Every occurrence is marked.
pub fn matched(command: &str, terms: &[String]) -> Option<Vec<Range<usize>>> {
    let chars: Vec<(usize, char)> = command.char_indices().map(|(i, c)| (i, fold(c))).collect();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for term in terms {
        let t: Vec<char> = term.chars().collect();
        if t.is_empty() {
            continue;
        }
        let mut found = false;
        let mut k = 0;
        while k + t.len() <= chars.len() {
            if chars[k..k + t.len()].iter().map(|&(_, c)| c).eq(t.iter().copied()) {
                let end = chars.get(k + t.len()).map_or(command.len(), |&(i, _)| i);
                ranges.push(chars[k].0..end);
                found = true;
                k += t.len();
            } else {
                k += 1;
            }
        }
        if !found {
            return None;
        }
    }
    ranges.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in ranges {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    Some(merged)
}

/// How long ago `time` was at `now`, short: "now", "5m", "3h", "2d", then
/// the day ("12 Dec"), with the year past a year ("12 Dec 2024").
/// `offset` is the local time's offset from UTC in seconds.
pub fn age(now: u64, time: u64, offset: i64) -> String {
    let d = now.saturating_sub(time);
    const MIN: u64 = 60;
    const HOUR: u64 = 60 * MIN;
    const DAY: u64 = 24 * HOUR;
    if d < MIN {
        return "now".into();
    }
    if d < HOUR {
        return format!("{}m", d / MIN);
    }
    if d < DAY {
        return format!("{}h", d / HOUR);
    }
    if d < 7 * DAY {
        return format!("{}d", d / DAY);
    }
    let (y, m, day) = civil((time as i64 + offset).div_euclid(DAY as i64));
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS[(m - 1) as usize];
    if d < 365 * DAY { format!("{day} {month}") } else { format!("{day} {month} {y}") }
}

/// The date of day `days` since 1970-01-01 (Howard Hinnant's algorithm).
pub(crate) fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The local time's offset from UTC at `now`, in seconds.
pub fn local_offset(now: u64) -> i64 {
    let t = now as libc::time_t;
    // SAFETY: `tm` is written by localtime_r, which reads only `t`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { !libc::localtime_r(&t, &mut tm).is_null() };
    if ok { tm.tm_gmtoff } else { 0 }
}

/// Seconds since the epoch now.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A command on one row: its lines joined by " ↵ ", tabs as spaces, cut
/// to `SHOWN_CHARS`; and where the bytes at `ranges` of the command went.
pub fn one_line(command: &str, ranges: &[Range<usize>]) -> (String, Vec<usize>) {
    let mut text = String::new();
    let mut hits = Vec::new();
    for (n, (i, c)) in command.char_indices().enumerate() {
        if n >= SHOWN_CHARS {
            break;
        }
        if ranges.iter().any(|r| r.contains(&i)) {
            hits.push(text.len());
        }
        match c {
            '\n' => text.push_str(" ↵ "),
            '\r' => {}
            c if c.is_control() => text.push(' '),
            c => text.push(c),
        }
    }
    (text, hits)
}

/// What the background read delivers: the commands, newest first, or why
/// there are none.
type Loaded = (Vec<Entry>, Option<String>);

/// The history of `shell` at `path`, ordered: an empty list and a note
/// when it cannot be read.
pub fn load(shell: Shell, path: &Path, shown: &str) -> Loaded {
    match read_tail(path, shell, TAIL) {
        Ok(bytes) => (order(parse(&bytes, shell), MAX_ENTRIES), None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Vec::new(), Some(format!("No history at {shown}"))),
        Err(_) => (Vec::new(), Some(format!("Cannot read {shown}"))),
    }
}

/// A command of the list, with its folded text for matching.
struct Item {
    entry: Entry,
    folded: String,
}

/// The palette open in a window.
pub struct History {
    pub query: String,
    /// IME composition, matched as if typed after the query.
    pub preedit: String,
    /// The history file, as shown ("~/.zsh_history"); empty when unknown.
    pub source: String,
    items: Vec<Item>,
    /// Indices into `items` of the commands that match, newest first.
    shown: Vec<u32>,
    pub selected: usize,
    pub scroll: usize,
    /// Trackpad scrolling not yet worth a whole row, in pixels.
    pub scroll_px: f64,
    /// Changes whenever what the list shows changes, apart from the
    /// selection and the scroll position.
    pub rev: u64,
    /// Why the list is empty: no history file, or none NyX knows.
    pub note: Option<String>,
    /// Filled by the background read.
    pending: Option<Arc<Mutex<Option<Loaded>>>>,
}

impl History {
    /// Opens on the history `env` points at, read on a background thread;
    /// `wake` is called when it is in. `shown` turns a path into what the
    /// panel shows.
    pub fn open(env: &Env, shown: impl Fn(&Path) -> String, wake: impl Fn() + Send + 'static) -> History {
        let mut h = History::empty();
        let Some((shell, path)) = source(env) else {
            h.note = Some("No history: the shell is not zsh, bash or fish".into());
            return h;
        };
        h.source = shown(&path);
        let slot = Arc::new(Mutex::new(None));
        let label = h.source.clone();
        let spawned = std::thread::Builder::new().name("nyx-history".into()).spawn({
            let slot = slot.clone();
            move || {
                let loaded = load(shell, &path, &label);
                *slot.lock().unwrap() = Some(loaded);
                wake();
            }
        });
        match spawned {
            Ok(_) => h.pending = Some(slot),
            Err(_) => h.note = Some(format!("Cannot read {}", h.source)),
        }
        h
    }

    fn empty() -> History {
        History {
            query: String::new(),
            preedit: String::new(),
            source: String::new(),
            items: Vec::new(),
            shown: Vec::new(),
            selected: 0,
            scroll: 0,
            scroll_px: 0.0,
            rev: 0,
            note: None,
            pending: None,
        }
    }

    /// A palette on `entries` (newest first) at once.
    #[cfg(test)]
    pub fn with(entries: Vec<Entry>) -> History {
        let mut h = History::empty();
        h.set(entries);
        h
    }

    fn set(&mut self, entries: Vec<Entry>) {
        self.items = entries.into_iter().map(|entry| Item { folded: fold_str(&entry.command), entry }).collect();
        self.selected = 0;
        self.scroll = 0;
        self.refilter();
    }

    /// Takes the commands when the background read is done; true when it
    /// just was.
    pub fn poll(&mut self) -> bool {
        let Some(slot) = self.pending.as_ref() else {
            return false;
        };
        let Some((entries, note)) = slot.lock().unwrap().take() else {
            return false;
        };
        self.pending = None;
        self.note = note;
        self.set(entries);
        true
    }

    /// The history is still being read.
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    /// The text matched: the query and the composition.
    pub fn text(&self) -> String {
        format!("{}{}", self.query, self.preedit)
    }

    /// Matches the text again. The selection goes back to the newest
    /// command that matches.
    pub fn refilter(&mut self) {
        let terms = terms(&self.text());
        self.shown = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| terms.iter().all(|t| it.folded.contains(t.as_str())))
            .map(|(i, _)| i as u32)
            .collect();
        self.selected = 0;
        self.scroll = 0;
        self.scroll_px = 0.0;
        self.rev += 1;
    }

    pub fn push(&mut self, text: &str) {
        let text = text.chars().map(|c| if c == '\t' { ' ' } else { c });
        self.query.extend(text.filter(|c| !c.is_control()));
        self.refilter();
    }

    /// Removes the last character as seen: a whole grapheme cluster.
    pub fn pop(&mut self) {
        use unicode_segmentation::UnicodeSegmentation;
        let end = self.query.grapheme_indices(true).next_back().map_or(0, |(i, _)| i);
        self.query.truncate(end);
        self.refilter();
    }

    /// Removes the word before the end of the query, and the spaces after
    /// it.
    pub fn pop_word(&mut self) {
        let trimmed = self.query.trim_end_matches(' ').len();
        let start = self.query[..trimmed].char_indices().rev().find(|&(_, c)| c == ' ').map_or(0, |(i, c)| i + c.len_utf8());
        self.query.truncate(start);
        self.refilter();
    }

    pub fn clear(&mut self) {
        self.query.clear();
        self.refilter();
    }

    /// Commands that match.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    /// Commands in the history.
    pub fn total(&self) -> usize {
        self.items.len()
    }

    /// Command of row `row`.
    pub fn entry(&self, row: usize) -> Option<&Entry> {
        self.shown.get(row).map(|&i| &self.items[i as usize].entry)
    }

    /// Move the selection; `rows` is how many rows the list shows.
    pub fn step(&mut self, delta: isize, rows: usize) {
        let n = self.len() as isize;
        if n == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(n) as usize;
        self.reveal(rows);
    }

    /// Move the selection a page, stopping at the ends.
    pub fn page(&mut self, pages: isize, rows: usize) {
        let n = self.len();
        if n == 0 {
            return;
        }
        let to = self.selected as isize + pages * rows.max(1) as isize;
        self.selected = to.clamp(0, n as isize - 1) as usize;
        self.reveal(rows);
    }

    /// Scroll so the selection is in view, without empty rows at the end.
    pub fn reveal(&mut self, rows: usize) {
        let max = self.len().saturating_sub(rows);
        self.scroll = crate::finder::scroll_to(self.selected, self.scroll, rows).min(max);
    }

    /// Scroll the list by whole rows; the selection stays where it is.
    pub fn scroll_by(&mut self, rows_delta: i32, rows: usize) {
        let max = self.len().saturating_sub(rows) as i64;
        self.scroll = (self.scroll as i64 + rows_delta as i64).clamp(0, max) as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn e(command: &str, time: Option<u64>) -> Entry {
        Entry { command: command.into(), time }
    }

    fn commands(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.command.as_str()).collect()
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn zsh_plain_and_extended() {
        let text = b"ls -la\n: 1700000000:0;git status\n: 1700000100:12;cargo test\n\n   \nmake\n";
        assert_eq!(
            parse(text, Shell::Zsh),
            [e("ls -la", None), e("git status", Some(1_700_000_000)), e("cargo test", Some(1_700_000_100)), e("make", None)]
        );
        // Not quite the extended form: kept as typed.
        assert_eq!(parse(b": 17x:0;a\n", Shell::Zsh), [e(": 17x:0;a", None)]);
        assert_eq!(parse(b": 5:0;\n", Shell::Zsh), []);
    }

    #[test]
    fn zsh_multi_line_commands() {
        let text = b": 1700000000:0;for f in *; do\\\n  echo $f\\\ndone\n: 1700000001:0;pwd\nprintf a\\\n";
        assert_eq!(
            parse(text, Shell::Zsh),
            [e("for f in *; do\n  echo $f\ndone", Some(1_700_000_000)), e("pwd", Some(1_700_000_001)), e("printf a", None)]
        );
    }

    #[test]
    fn zsh_metafied_bytes() {
        // "é" is C3 A9 and "ữ" E1 BB AF: 0x83 to 0xA2 are written as 0x83
        // and the byte XOR 0x20.
        let mut text = b": 1700000000:0;echo caf\xc3".to_vec();
        text.extend_from_slice(&[0x83, 0xA9 ^ 0x20]);
        text.extend_from_slice(b"\n: 1700000001:0;echo \xe1");
        text.extend_from_slice(&[0x83, 0xBB ^ 0x20, 0xAF]);
        text.extend_from_slice(b"\necho \xff\n");
        let got = parse(&text, Shell::Zsh);
        assert_eq!(commands(&got), ["echo café", "echo ữ", "echo \u{FFFD}"]);
    }

    #[test]
    fn bash_with_and_without_timestamps() {
        assert_eq!(parse(b"ls\ncd /tmp\n\nmake\n", Shell::Bash), [e("ls", None), e("cd /tmp", None), e("make", None)]);
        let text = b"old\n#1700000000\nls\n#1700000005\nfor i in 1 2; do\n echo $i\ndone\n#1700000009\nmake\n";
        assert_eq!(
            parse(text, Shell::Bash),
            [e("old", None), e("ls", Some(1_700_000_000)), e("for i in 1 2; do\n echo $i\ndone", Some(1_700_000_005)), e("make", Some(1_700_000_009))]
        );
        // A comment is a command when there are no timestamps.
        assert_eq!(parse(b"# notes\n", Shell::Bash), [e("# notes", None)]);
    }

    #[test]
    fn fish_records_and_escapes() {
        let text = b"- cmd: echo a\\\\b\n  when: 1700000000\n- cmd: printf 'x\\ny'\n  when: 1700000010\n  paths:\n    - x\n- cmd: ls\n- cmd: \n  when: 5\n";
        assert_eq!(
            parse(text, Shell::Fish),
            [e("echo a\\b", Some(1_700_000_000)), e("printf 'x\ny'", Some(1_700_000_010)), e("ls", None)]
        );
        assert_eq!(fish_unescape("a\\tb\\"), "a\\tb\\");
    }

    #[test]
    fn newest_first_without_repeats() {
        let entries = vec![
            e("a", Some(10)),
            e("b", Some(30)),
            e("c", Some(20)),
            e("a", Some(25)),
            e("d", Some(30)),
            e("  ", Some(40)),
        ];
        // `d` and `b` share a time: the later in the file first.
        assert_eq!(commands(&order(entries, 100)), ["d", "b", "a", "c"]);
        // Without times, the file's order backwards.
        let plain = vec![e("x", None), e("y", None), e("x", None), e("z", None)];
        assert_eq!(commands(&order(plain, 100)), ["z", "x", "y"]);
        // A command without a time is as new as the one before it.
        let mixed = vec![e("old", None), e("t1", Some(100)), e("after", None), e("t0", Some(50))];
        assert_eq!(commands(&order(mixed, 100)), ["after", "t1", "t0", "old"]);
        let many: Vec<Entry> = (0..50).map(|i| e(&format!("c{i}"), Some(i))).collect();
        assert_eq!(commands(&order(many, 3)), ["c49", "c48", "c47"]);
    }

    #[test]
    fn filter_keeps_the_order_and_marks_the_words() {
        let spans = |command: &str, query: &str| matched(command, &terms(query)).map(|r| r.iter().map(|r| (r.start, r.end)).collect::<Vec<_>>());
        assert_eq!(terms("  Git  ST "), ["git", "st"]);
        assert_eq!(spans("git status && git stash", "  Git  ST "), Some(vec![(0, 3), (4, 6), (14, 17), (18, 20)]));
        assert_eq!(spans("git log", "git st"), None);
        assert_eq!(spans("anything", ""), Some(Vec::new()));
        // Case beyond ASCII, on whole characters.
        assert_eq!(spans("echo ÉCOLE", "éc"), Some(vec![(5, 8)]));
        // Overlapping terms merge.
        assert_eq!(spans("abcd", "abc bcd"), Some(vec![(0, 4)]));

        let mut h = History::with(vec![e("git push", Some(9)), e("ls", Some(8)), e("git status", Some(7)), e("GIT log", None)]);
        assert_eq!(h.len(), 4);
        h.push("git");
        let rows: Vec<&str> = (0..h.len()).map(|r| h.entry(r).unwrap().command.as_str()).collect();
        assert_eq!(rows, ["git push", "git status", "GIT log"]);
        h.push(" s");
        assert_eq!(h.len(), 2);
        h.preedit = "t".into();
        h.refilter();
        assert_eq!(h.entry(0).unwrap().command, "git status");
        h.preedit.clear();
        h.pop_word();
        assert_eq!(h.query, "git ");
        h.clear();
        assert_eq!(h.len(), 4);
    }

    #[test]
    fn one_line_joins_lines_and_keeps_the_marks() {
        let cmd = "for x in a\n  echo x\ndone";
        let ranges = matched(cmd, &terms("x")).unwrap();
        let (text, hits) = one_line(cmd, &ranges);
        assert_eq!(text, "for x in a ↵   echo x ↵ done");
        assert_eq!(hits.iter().map(|&i| &text[i..i + 1]).collect::<String>(), "xx");
        let long = "y".repeat(1000);
        assert_eq!(one_line(&long, &[]).0.len(), SHOWN_CHARS);
    }

    #[test]
    fn ages() {
        let now = 1_766_000_000; // 17 Dec 2025, 19:33 UTC
        assert_eq!(age(now, now, 0), "now");
        assert_eq!(age(now, now + 500, 0), "now");
        assert_eq!(age(now, now - 59, 0), "now");
        assert_eq!(age(now, now - 300, 0), "5m");
        assert_eq!(age(now, now - 3 * 3600 - 5, 0), "3h");
        assert_eq!(age(now, now - 2 * 86_400, 0), "2d");
        assert_eq!(age(now, now - 6 * 86_400, 0), "6d");
        assert_eq!(age(now, now - 7 * 86_400, 0), "10 Dec");
        // The local day, not UTC's.
        assert_eq!(age(now, now - 7 * 86_400, 5 * 3600), "11 Dec");
        assert_eq!(age(now, 1_709_208_000, 0), "29 Feb 2024");
        assert_eq!(age(now, 0, 0), "1 Jan 1970");
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(-1), (1969, 12, 31));
    }

    #[test]
    fn tail_starts_at_a_record() {
        let dir = temp_dir("tail");
        let write = |name: &str, text: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, text).unwrap();
            p
        };
        // zsh: the cut lands inside a multi-line command.
        let z = write("z", b": 1:0;first\n: 2:0;one\\\ntwo\\\nthree\n: 3:0;last\n");
        let len = std::fs::metadata(&z).unwrap().len();
        let tail = read_tail(&z, Shell::Zsh, len - 16).unwrap();
        assert_eq!(commands(&parse(&tail, Shell::Zsh)), ["last"]);
        // Small enough: all of it.
        assert_eq!(parse(&read_tail(&z, Shell::Zsh, TAIL).unwrap(), Shell::Zsh).len(), 3);
        // bash with timestamps: from the next one.
        let b = write("b", b"#1\naaaa\n#2\nbbbb\ncccc\n#3\ndddd\n");
        let len = std::fs::metadata(&b).unwrap().len();
        let tail = read_tail(&b, Shell::Bash, len - 13).unwrap();
        assert_eq!(parse(&tail, Shell::Bash), [e("dddd", Some(3))]);
        // bash without: from the next line.
        let b = write("b2", b"aaaa\nbbbb\ncccc\n");
        assert_eq!(commands(&parse(&read_tail(&b, Shell::Bash, 12).unwrap(), Shell::Bash)), ["bbbb", "cccc"]);
        // fish: from the next `- cmd:`.
        let f = write("f", b"- cmd: one\n  when: 1\n  paths:\n    - a\n- cmd: two\n  when: 2\n");
        let tail = read_tail(&f, Shell::Fish, 30).unwrap();
        assert_eq!(parse(&tail, Shell::Fish), [e("two", Some(2))]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn where_the_history_is() {
        let home = PathBuf::from("/home/me");
        let env = |shell: &str| Env { shell: Some(shell.into()), home: Some(home.clone()), ..Env::default() };
        assert_eq!(source(&env("/bin/zsh")), Some((Shell::Zsh, home.join(".zsh_history"))));
        assert_eq!(source(&env("-bash")), Some((Shell::Bash, home.join(".bash_history"))));
        assert_eq!(source(&env("/opt/homebrew/bin/fish")), Some((Shell::Fish, home.join(".local/share/fish/fish_history"))));
        assert_eq!(source(&env("/bin/tcsh")), None);
        let zdot = Env { zdotdir: Some("/z".into()), ..env("zsh") };
        assert_eq!(source(&zdot), Some((Shell::Zsh, PathBuf::from("/z/.zsh_history"))));
        let xdg = Env { xdg_data_home: Some("/x".into()), ..env("fish") };
        assert_eq!(source(&xdg), Some((Shell::Fish, PathBuf::from("/x/fish/fish_history"))));
        // $HISTFILE wins, but not for fish, which has none.
        let hist = Env { histfile: Some("/h/hist".into()), ..env("bash") };
        assert_eq!(source(&hist), Some((Shell::Bash, PathBuf::from("/h/hist"))));
        let hist = Env { histfile: Some("/h/hist".into()), ..env("fish") };
        assert_eq!(source(&hist).unwrap().1, home.join(".local/share/fish/fish_history"));
        let unknown = Env { histfile: Some("/h/.zsh_history".into()), ..env("tcsh") };
        assert_eq!(source(&unknown), Some((Shell::Zsh, PathBuf::from("/h/.zsh_history"))));
    }

    #[test]
    fn opens_in_the_background() {
        let dir = temp_dir("open");
        std::fs::write(dir.join(".zsh_history"), b": 1:0;old\n: 2:0;new\n: 3:0;old\n").unwrap();
        let env = Env { shell: Some("zsh".into()), home: Some(dir.clone()), ..Env::default() };
        let mut h = History::open(&env, |p| p.display().to_string(), || {});
        let deadline = Instant::now() + Duration::from_secs(10);
        while !h.poll() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!h.loading());
        assert_eq!((h.total(), h.note.as_deref()), (2, None));
        assert_eq!(h.entry(0).unwrap().command, "old");
        h.step(1, 9);
        assert_eq!(h.entry(h.selected).unwrap().command, "new");
        // A missing file is a note, not an error.
        let _ = std::fs::remove_dir_all(&dir);
        let mut h = History::open(&env, |_| "~/.zsh_history".into(), || {});
        let deadline = Instant::now() + Duration::from_secs(10);
        while !h.poll() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!((h.total(), h.note.as_deref()), (0, Some("No history at ~/.zsh_history")));
        let h = History::open(&Env::default(), |_| String::new(), || {});
        assert!(!h.loading() && h.note.is_some());
    }

    #[test]
    fn page_and_scroll_stop_at_the_ends() {
        let mut h = History::with((0..30).map(|i| e(&format!("c{i}"), Some(100 - i))).collect());
        h.page(1, 9);
        assert_eq!((h.selected, h.scroll), (9, 1));
        h.page(5, 9);
        assert_eq!((h.selected, h.scroll), (29, 21));
        h.step(1, 9);
        assert_eq!((h.selected, h.scroll), (0, 0));
        h.scroll_by(100, 9);
        assert_eq!(h.scroll, 21);
    }
}
