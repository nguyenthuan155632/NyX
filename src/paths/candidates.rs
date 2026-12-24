use std::ops::Range;
use std::path::{Path, PathBuf};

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
pub(super) fn diff_like(text: &[char]) -> bool {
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
