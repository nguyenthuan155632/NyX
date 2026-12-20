//! Finding links under the pointer: OSC 8 hyperlinks first, then URLs
//! recognised in the text.

use std::sync::Arc;

use crate::cell::Flags;
use crate::selection::{line_end, line_start};
use crate::term::{Point, Terminal};

/// A link and the cells it covers (inclusive, in text order).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Link {
    pub uri: String,
    pub start: Point,
    pub end: Point,
    /// True for OSC 8 hyperlinks, false for URLs found in the text.
    pub explicit: bool,
}

/// Schemes recognised in plain text.
const SCHEMES: &[&str] = &[
    "https://",
    "http://",
    "file://",
    "ftp://",
    "sftp://",
    "ssh://",
    "git://",
    "gemini://",
    "gopher://",
    "news:",
    "mailto:",
];

/// Longest logical line scanned for URLs, in rows.
const MAX_ROWS: i32 = 64;

pub(crate) fn link_at(term: &Terminal, p: Point) -> Option<Link> {
    if let Some(link) = explicit_at(term, p) {
        return Some(link);
    }
    url_at(term, p)
}

fn explicit_at(term: &Terminal, p: Point) -> Option<Link> {
    let row = term.row(p.line)?;
    let cell = row.cells().get(p.col)?;
    let link = row.extra(cell)?.hyperlink.clone()?;
    let same = |q: Point| -> bool {
        term.row(q.line)
            .and_then(|r| r.cells().get(q.col).and_then(|c| r.extra(c)))
            .and_then(|e| e.hyperlink.as_ref())
            .is_some_and(|h| Arc::ptr_eq(h, &link) || **h == *link)
    };
    let cols = term.cols();
    let step_back = |q: Point| -> Option<Point> {
        if q.col > 0 {
            Some(Point::new(q.line, q.col - 1))
        } else if term.row(q.line - 1).is_some_and(|r| r.is_wrapped()) {
            Some(Point::new(q.line - 1, cols - 1))
        } else {
            None
        }
    };
    let step_fwd = |q: Point| -> Option<Point> {
        if q.col + 1 < cols {
            Some(Point::new(q.line, q.col + 1))
        } else if term.row(q.line).is_some_and(|r| r.is_wrapped()) {
            Some(Point::new(q.line + 1, 0))
        } else {
            None
        }
    };
    let mut start = p;
    while let Some(q) = step_back(start) {
        if !same(q) {
            break;
        }
        start = q;
    }
    let mut end = p;
    while let Some(q) = step_fwd(end) {
        if !same(q) {
            break;
        }
        end = q;
    }
    Some(Link {
        uri: link.uri.clone(),
        start,
        end,
        explicit: true,
    })
}

fn is_url_char(c: char) -> bool {
    !(c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '<' | '>' | '"' | '`' | '{' | '}' | '|' | '\\' | '^' | '\u{FFFD}'
        ))
}

/// The logical (soft-wrapped) line around `p` as characters, each with
/// its cell (a cell's combining marks follow its character, with the same
/// cell), at most `MAX_ROWS` rows either way; and the index of the
/// character at `p` (a wide character's second cell counts as it).
pub(crate) fn line_chars(term: &Terminal, p: Point) -> Option<(Vec<(char, Point)>, usize)> {
    let first = line_start(term, p.line).max(p.line - MAX_ROWS);
    let last = line_end(term, p.line).min(p.line + MAX_ROWS);
    let mut chars: Vec<(char, Point)> = Vec::new();
    for line in first..=last {
        let row = term.row(line)?;
        for (x, cell) in row.cells().iter().enumerate() {
            if cell
                .flags
                .intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER)
            {
                continue;
            }
            chars.push((cell.ch, Point::new(line, x)));
            // Combining marks are part of the text, in the same cell.
            for &c in row.zerowidth(x) {
                chars.push((c, Point::new(line, x)));
            }
        }
    }
    let target = chars.iter().position(|&(_, q)| {
        q == p
            || (q.line == p.line
                && q.col + 1 == p.col
                && term
                    .cell(p)
                    .is_some_and(|c| c.flags.contains(Flags::WIDE_SPACER)))
    })?;
    Some((chars, target))
}

fn url_at(term: &Terminal, p: Point) -> Option<Link> {
    let (chars, target) = line_chars(term, p)?;
    let text: Vec<char> = chars.iter().map(|c| c.0).collect();
    let mut i = 0;
    while i < text.len() {
        let Some(scheme) = SCHEMES.iter().find(|s| starts_with(&text[i..], s)) else {
            i += 1;
            continue;
        };
        if i > 0 && (text[i - 1].is_alphanumeric() || text[i - 1] == '+' || text[i - 1] == '.') {
            i += 1;
            continue;
        }
        let mut j = i + scheme.chars().count();
        while j < text.len() && is_url_char(text[j]) {
            j += 1;
        }
        let end = trim_url_end(&text[i..j]) + i;
        if end > i + scheme.chars().count() && target >= i && target < end {
            return Some(Link {
                uri: text[i..end].iter().collect(),
                start: chars[i].1,
                end: chars[end - 1].1,
                explicit: false,
            });
        }
        i = j.max(i + 1);
    }
    None
}

fn starts_with(text: &[char], s: &str) -> bool {
    let mut it = text.iter();
    s.chars()
        .all(|c| it.next().is_some_and(|&t| t.eq_ignore_ascii_case(&c)))
}

/// Length of the URL once trailing punctuation and unbalanced closing
/// brackets (that belong to the surrounding prose) are removed.
fn trim_url_end(url: &[char]) -> usize {
    let mut end = url.len();
    while let Some(&c) = url[..end].last() {
        let drop = match c {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '*' => true,
            ')' | ']' => {
                let open = if c == ')' { '(' } else { '[' };
                let opens = url[..end].iter().filter(|&&x| x == open).count();
                let closes = url[..end].iter().filter(|&&x| x == c).count();
                closes > opens
            }
            _ => false,
        };
        if !drop {
            break;
        }
        end -= 1;
    }
    end
}
