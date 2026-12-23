//! Finding things in a pane's text: the scrollback search (⌘F), the shell
//! prompts ⌘↑ / ⌘↓ jump between, and the lines ⌘A selects. Pure functions
//! of the terminal's text; `main.rs` applies their results.

use nyx_vt::{Flags, Point, SemanticMark, Terminal};

/// One match: its first and last cell as (absolute line, column), both
/// inclusive. Absolute lines stay the same while the text scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub start: (u64, usize),
    pub end: (u64, usize),
}

/// `c` for a case-insensitive comparison. Characters whose lowercase form
/// is more than one character stay as they are. Final sigma (ς) and long
/// s (ſ) are lowercase letters that stand for σ and s, so they fold to
/// those, as Σ and S do.
fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some('\u{3c2}'), None) => '\u{3c3}',
        (Some('\u{17f}'), None) => 's',
        (Some(l), None) => l,
        _ => c,
    }
}

/// Append `c` to `out` in the form that is compared: case folded, a
/// precomposed letter split into its base and combining marks (so `é` and
/// `e` + U+0301 are equal), a tab as a space. Variation selectors are left
/// out, so an emoji matches with or without U+FE0F.
pub fn push_norm(c: char, out: &mut Vec<char>) {
    if matches!(c, '\u{fe0e}' | '\u{fe0f}') {
        return;
    }
    let c = if c == '\t' { ' ' } else { fold(c) };
    match DECOMPOSED.binary_search_by_key(&c, |&(k, _)| k) {
        Ok(i) => out.extend(DECOMPOSED[i].1.chars().map(fold)),
        Err(_) => out.push(c),
    }
}

/// Combining class of the marks in U+0300..U+036F, the ones the
/// decompositions use; any other character counts as a base (0).
pub fn combining_class(c: char) -> u8 {
    let i = c as usize;
    if (0x300..0x370).contains(&i) { COMBINING_CLASS[i - 0x300] } else { 0 }
}

/// Put each run of combining marks in canonical order (by class, keeping
/// the order of marks of the same class), so marks typed in either order
/// compare equal.
fn reorder(s: &mut [char]) {
    for i in 1..s.len() {
        let class = combining_class(s[i]);
        if class == 0 {
            continue;
        }
        let mut j = i;
        while j > 0 && combining_class(s[j - 1]) > class {
            s.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// `query` in the form that is compared; see `push_norm`.
fn needle(query: &str) -> Vec<char> {
    let mut out = Vec::new();
    for c in query.chars() {
        push_norm(c, &mut out);
    }
    reorder(&mut out);
    out
}

/// Every occurrence of `query` in the screen and scrollback, oldest first,
/// ignoring case. A soft-wrapped line is searched as one line, so a match
/// may continue on the next row. Matches do not overlap, and start and end
/// on whole cells: `cafe` does not match the first four cells of `café`.
/// The app searches through `FindState`, which gives the same matches.
#[cfg(test)]
pub fn find_matches(term: &Terminal, query: &str) -> Vec<Match> {
    let mut out = Vec::new();
    let g = term.grid();
    search_rows(term, &needle(query), g.oldest_abs(), g.scrolled() + term.lines() as u64, &mut out);
    out
}

/// One logical line in searchable form: its normalised characters, the
/// index into `cells` of the cell each one comes from, and the cells as
/// (absolute line, first column, last column).
#[derive(Default)]
struct Line {
    text: Vec<char>,
    owner: Vec<usize>,
    cells: Vec<(u64, usize, usize)>,
}

impl Line {
    fn clear(&mut self) {
        self.text.clear();
        self.owner.clear();
        self.cells.clear();
    }

    /// Whether a match may start or end before `text[k]`: the end of the
    /// text or the first character of a cell.
    fn boundary(&self, k: usize) -> bool {
        k == 0 || k >= self.text.len() || self.owner[k] != self.owner[k - 1]
    }
}

/// Append the cells of absolute line `abs` to `line` in searchable form.
/// Returns whether the row wraps into the next one, or `None` when the
/// grid does not hold it.
fn push_row(term: &Terminal, abs: u64, line: &mut Line) -> Option<bool> {
    let row = term.grid().row_abs(abs)?;
    let wrapped = row.is_wrapped();
    let cells = row.cells();
    let end = if wrapped { cells.len() } else { row.content_len() };
    let mut x = 0;
    while x < end {
        let cell = &cells[x];
        if cell.flags.intersects(Flags::WIDE_SPACER | Flags::LEADING_SPACER) {
            x += 1;
            continue;
        }
        let mut last = if cell.flags.contains(Flags::WIDE) { x + 1 } else { x };
        if cell.ch == '\t' {
            // The blanks a tab skipped belong to it, as when copying, so
            // the tab reads as one space.
            while last + 1 < end && cells[last + 1].ch == ' ' && !term.is_tab_stop(last + 1) {
                last += 1;
            }
        }
        let first = line.text.len();
        push_norm(cell.ch, &mut line.text);
        for &z in row.zerowidth(x) {
            push_norm(z, &mut line.text);
        }
        reorder(&mut line.text[first..]);
        line.owner.resize(line.text.len(), line.cells.len());
        line.cells.push((abs, x, last.min(cells.len() - 1)));
        x = last + 1;
    }
    Some(wrapped)
}

/// Append the matches of `needle` in absolute lines `from..to`, which must
/// start a logical line; the last one is searched as ending at `to`.
fn search_rows(term: &Terminal, needle: &[char], from: u64, to: u64, out: &mut Vec<Match>) {
    search_rows_after(term, needle, from, to, None, out);
}

/// `search_rows`, except that `from` may be part way through a logical
/// line, searched from there on, and that the search starts after the cell
/// at `after` (absolute line, column) when that lies in the rows searched,
/// as if a match had ended there.
fn search_rows_after(
    term: &Terminal,
    needle: &[char],
    from: u64,
    to: u64,
    after: Option<(u64, usize)>,
    out: &mut Vec<Match>,
) {
    if needle.is_empty() {
        return;
    }
    let mut line = Line::default();
    for abs in from..to {
        if push_row(term, abs, &mut line) == Some(false) {
            search_line(&line, needle, after, out);
            line.clear();
        }
    }
    search_line(&line, needle, after, out);
}

/// The match of `needle_len` characters at `text[i..]`.
fn match_at(line: &Line, i: usize, needle_len: usize) -> Match {
    let (a, b) = (line.cells[line.owner[i]], line.cells[line.owner[i + needle_len - 1]]);
    Match {
        start: (a.0, a.1),
        end: (b.0, b.2),
    }
}

/// Append the matches of `needle` in `line`, from its first cell after
/// `after` on.
fn search_line(line: &Line, needle: &[char], after: Option<(u64, usize)>, out: &mut Vec<Match>) {
    let (text, n) = (&line.text, needle.len());
    let mut i = after.map_or(0, |a| {
        line.owner.partition_point(|&o| {
            let c = line.cells[o];
            (c.0, c.1) <= a
        })
    });
    while i + n <= text.len() {
        if line.boundary(i) && line.boundary(i + n) && text[i..i + n] == *needle {
            out.push(match_at(line, i, n));
            i += n;
        } else {
            i += 1;
        }
    }
}

/// Search the logical line that goes on from absolute line `from`, the
/// oldest row held, after the scrollback dropped the rows before it, until
/// the search agrees with `old`, the matches found before they went.
/// Matches do not overlap, so a search depends on where earlier ones
/// ended; once this one stands on a cell that no old match covered past
/// its first cell, both go on alike, and the old matches from that cell
/// on still hold. Appends the matches before that cell and returns it (the
/// start of the next row when the line ends first). Only rows before
/// `limit` are read: `None` when they do not settle it.
fn resync(term: &Terminal, needle: &[char], from: u64, limit: u64, old: &[Match], out: &mut Vec<Match>) -> Option<(u64, usize)> {
    let n = needle.len();
    let mut line = Line::default();
    let (mut next, mut ended) = (from, false);
    let mut i = 0;
    // Read rows until the line holds `len` characters or ends; `false`
    // when that needs a row from `limit` on.
    let fill = |line: &mut Line, next: &mut u64, ended: &mut bool, len: usize| {
        while !*ended && line.text.len() < len {
            if *next >= limit {
                return false;
            }
            *ended = push_row(term, *next, line) != Some(true);
            *next += 1;
        }
        true
    };
    loop {
        if !fill(&mut line, &mut next, &mut ended, i + 1) {
            return None;
        }
        if i >= line.text.len() {
            return Some((next, 0));
        }
        if line.boundary(i) {
            let c = line.cells[line.owner[i]];
            let at = (c.0, c.1);
            let k = old.partition_point(|m| m.start < at);
            if k == 0 || old[k - 1].end < at {
                return Some(at);
            }
        }
        if !fill(&mut line, &mut next, &mut ended, i + n) {
            return None;
        }
        if i + n > line.text.len() {
            // The line ends too soon for another match.
            return Some((next, 0));
        }
        if line.boundary(i) && line.boundary(i + n) && line.text[i..i + n] == *needle {
            out.push(match_at(&line, i, n));
            i += n;
        } else {
            i += 1;
        }
    }
}

/// The part of the terminal a search covered, to tell whether a later
/// search can start where it left off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    /// Absolute line of the oldest row held.
    oldest: u64,
    /// Absolute line of the top screen row: the rows above it were in the
    /// scrollback, which changes only by losing its oldest rows and the
    /// leading spacer of its last row (see `update_matches`).
    top: u64,
    cols: usize,
    lines: usize,
    alt: bool,
    alt_clears: u64,
    resets: u64,
    /// A hash of the tab stops, which decide the blanks a tab covers.
    tabs: u64,
}

impl Scope {
    fn of(term: &Terminal) -> Scope {
        let g = term.grid();
        // FNV-1a over the columns that are stops.
        let mut tabs = 0xcbf2_9ce4_8422_2325_u64;
        for x in (0..term.cols()).filter(|&x| term.is_tab_stop(x)) {
            tabs = (tabs ^ x as u64).wrapping_mul(0x0100_0000_01b3);
        }
        Scope {
            oldest: g.oldest_abs(),
            top: g.scrolled(),
            cols: term.cols(),
            lines: term.lines(),
            alt: term.is_alt_screen(),
            alt_clears: term.alt_screen_clears(),
            resets: term.resets(),
            tabs,
        }
    }

    /// The same screen at the same size, read the same way: a resize may
    /// reflow every row, a switch of screens or a reset shows other rows
    /// altogether (a reset numbers them from 0 again), and other tab stops
    /// give tabs in every row other blanks.
    fn same_screen(&self, other: &Scope) -> bool {
        (self.cols, self.lines, self.alt, self.alt_clears, self.resets, self.tabs)
            == (other.cols, other.lines, other.alt, other.alt_clears, other.resets, other.tabs)
    }
}

/// Bring `matches`, the matches of `needle` when the terminal was at
/// `prev`, up to date, searching again only what may have changed since:
/// the screen then, the row above it and the rows below it (from far
/// enough before them to catch a match that reaches into them), and the
/// start of the oldest
/// line left when the scrollback dropped its oldest rows. Without a usable
/// `prev` everything is searched. Gives the same matches as
/// `find_matches`.
fn update_matches(term: &Terminal, needle: &[char], matches: &mut Vec<Match>, prev: Option<Scope>) -> Scope {
    let now = Scope::of(term);
    let g = term.grid();
    let end = now.top + now.lines as u64;
    let full = |matches: &mut Vec<Match>| {
        matches.clear();
        search_rows(term, needle, now.oldest, end, matches);
        now
    };
    // The rows above the old top row were in the scrollback and do not
    // change, except for losing the oldest ones, and for the last of them:
    // a wide character written at the start of the top row takes away the
    // leading spacer at the end of the row above. So the rows before
    // `stable` are as they were.
    let stable = |p: &Scope| p.top.saturating_sub(1);
    let usable = |p: &Scope| p.same_screen(&now) && now.top >= p.top && now.oldest >= p.oldest && now.oldest < stable(p);
    let Some(prev) = prev.filter(usable).filter(|_| !needle.is_empty()) else {
        return full(matches);
    };
    let stable = stable(&prev);
    // The old matches that end before `stable` still hold, from where a
    // search from the new oldest row agrees with them on.
    let mut out = Vec::new();
    let mut keep = (now.oldest, 0);
    if now.oldest > prev.oldest {
        match resync(term, needle, now.oldest, stable, matches, &mut out) {
            Some(at) => keep = at,
            None => return full(matches),
        }
    }
    let from_keep = matches.partition_point(|m| m.start < keep);
    out.extend(matches[from_keep..].iter().take_while(|m| m.start.0 < stable).filter(|m| m.end.0 < stable));
    // Search again from `stable`, or from as many rows before it as hold
    // the needle's length less one in characters: a match that starts
    // further back ends before `stable`. Counting characters rather than
    // cells takes in wide characters, tabs and marks alike. The search goes
    // on after the last match kept.
    let n = needle.len();
    let mut from = stable;
    let mut chars = 0;
    let mut row = Line::default();
    while chars + 1 < n && from > now.oldest && g.row_abs(from - 1).is_some_and(|r| r.is_wrapped()) {
        from -= 1;
        row.clear();
        push_row(term, from, &mut row);
        chars += row.text.len();
    }
    let after = out.last().map(|m| m.end);
    search_rows_after(term, needle, from, end, after, &mut out);
    *matches = out;
    now
}

/// The match to show first: the newest one that starts at or above
/// `bottom` (the absolute line at the bottom of the view), else the oldest
/// one below it.
pub fn first_current(matches: &[Match], bottom: u64) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let below = matches.partition_point(|m| m.start.0 <= bottom);
    Some(below.saturating_sub(1))
}

/// The part of a pane's view the search field covers: the top `rows`
/// rows, from column `col` to the right edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cover {
    pub rows: usize,
    pub col: usize,
}

impl Cover {
    /// The cells of a grid at `grid` (cells `cell_w` by `cell_h`) that
    /// `field` overlaps at least in part.
    pub fn under(field: crate::scene::Rect, grid: crate::scene::Rect, cell_w: f32, cell_h: f32) -> Cover {
        if field.w <= 0.0 || field.h <= 0.0 || cell_w <= 0.0 || cell_h <= 0.0 {
            return Cover::default();
        }
        let bottom = field.y + field.h - grid.y;
        Cover {
            rows: (bottom / cell_h).ceil().max(0.0) as usize,
            col: ((field.x - grid.x) / cell_w).floor().max(0.0) as usize,
        }
    }
}

/// The display offset that brings the first line of match `m` into view,
/// near the middle of it; `None` when it is in view already. Rows under
/// `cover` count as out of view when the match's columns there reach
/// under it.
pub fn reveal_offset(term: &Terminal, m: Match, cover: Cover) -> Option<usize> {
    let line = term.line_of_abs(m.start.0);
    let offset = term.display_offset() as i32;
    let lines = term.lines() as i32;
    let row = line + offset;
    let last_col = if m.end.0 == m.start.0 { m.end.1 } else { term.cols().saturating_sub(1) };
    let covered = row < cover.rows as i32 && last_col >= cover.col;
    if (0..lines).contains(&row) && !covered {
        return None;
    }
    // The middle row, or the first one below the field in a short view.
    let middle = (lines / 2).max(cover.rows as i32).min(lines - 1);
    let target = (middle - line).clamp(0, term.history_len() as i32);
    Some(target as usize)
}

/// Matches with the one that is current, for drawing.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Highlights {
    pub matches: Vec<Match>,
    pub current: Option<usize>,
}

impl Highlights {
    /// The parts of matches on absolute line `abs` of a grid `cols` wide,
    /// as (first column, last column, is the current match).
    pub fn on_line(&self, abs: u64, cols: usize) -> impl Iterator<Item = (usize, usize, bool)> + '_ {
        let from = self.matches.partition_point(|m| m.end.0 < abs);
        self.matches[from..]
            .iter()
            .enumerate()
            .take_while(move |(_, m)| m.start.0 <= abs)
            .map(move |(k, m)| {
                let first = if m.start.0 == abs { m.start.1 } else { 0 };
                let last = if m.end.0 == abs { m.end.1 } else { cols.saturating_sub(1) };
                (first, last, self.current == Some(from + k))
            })
    }
}

/// The search field of a window and what it found in one pane.
pub struct FindState {
    /// The pane searched: the one focused when the search opened.
    pub pane: u64,
    pub query: String,
    /// IME composition, shown after the query and searched with it.
    pub preedit: String,
    /// The text `found` was searched for.
    searched: Option<String>,
    /// What that search covered, so a search for new output can go on
    /// from there.
    scope: Option<Scope>,
    pub found: Highlights,
    /// The pane's text changed since the search ran.
    pub stale: bool,
}

impl FindState {
    pub fn new(pane: u64) -> Self {
        Self {
            pane,
            query: String::new(),
            preedit: String::new(),
            searched: None,
            scope: None,
            found: Highlights::default(),
            stale: false,
        }
    }

    /// What is searched for: the query plus any composition in progress.
    pub fn text(&self) -> String {
        format!("{}{}", self.query, self.preedit)
    }

    /// Add typed or pasted text; a tab becomes a space (as tabs in the pane
    /// are searched) and other control characters are dropped.
    pub fn push(&mut self, text: &str) {
        let text = text.chars().map(|c| if c == '\t' { ' ' } else { c });
        self.query.extend(text.filter(|c| !c.is_control()));
    }

    /// Delete the last character as seen (an emoji with its modifiers, a
    /// letter with its accents).
    pub fn pop(&mut self) {
        use unicode_segmentation::UnicodeSegmentation;
        let end = self.query.grapheme_indices(true).next_back().map_or(0, |(i, _)| i);
        self.query.truncate(end);
    }

    /// Delete the word before the end of the query, and the spaces after it.
    pub fn pop_word(&mut self) {
        let trimmed = self.query.trim_end_matches(' ').len();
        let start = self.query[..trimmed]
            .char_indices()
            .rev()
            .find(|&(_, c)| c == ' ')
            .map_or(0, |(i, c)| i + c.len_utf8());
        self.query.truncate(start);
    }

    /// Search again if the text or the pane's content changed. Returns the
    /// current match when the text changed, so the caller can bring it into
    /// view; a refresh for new output keeps the view where it is. For new
    /// output only the rows that may have changed are searched again.
    pub fn refresh(&mut self, term: &Terminal) -> Option<Match> {
        let text = self.text();
        let changed = self.searched.as_deref() != Some(text.as_str());
        // A resize, a switch of screens, a reset or new tab stops change
        // the text without output.
        let moved = self.scope.is_some_and(|s| !s.same_screen(&Scope::of(term)));
        if !changed && !self.stale && !moved {
            return None;
        }
        let before = self.found.current.map(|i| self.found.matches[i]);
        let prev = if changed { None } else { self.scope };
        self.scope = Some(update_matches(term, &needle(&text), &mut self.found.matches, prev));
        self.stale = false;
        let bottom = term.grid().visible_abs(term.lines() - 1);
        self.found.current = match before {
            // Same text, new output: stay on the same match, or the
            // nearest one at or above where it was.
            Some(m) if !changed => self
                .found
                .matches
                .iter()
                .position(|x| *x == m)
                .or_else(|| first_current(&self.found.matches, m.start.0)),
            _ => first_current(&self.found.matches, bottom),
        };
        self.searched = Some(text);
        if changed { self.current() } else { None }
    }

    pub fn current(&self) -> Option<Match> {
        self.found.current.map(|i| self.found.matches[i])
    }

    /// Move to the next match up (`older`) or down, wrapping around.
    pub fn step(&mut self, older: bool) -> Option<Match> {
        let n = self.found.matches.len();
        if n == 0 {
            return None;
        }
        let i = self.found.current.unwrap_or(0);
        self.found.current = Some(if older { (i + n - 1) % n } else { (i + 1) % n });
        self.current()
    }

    /// "3/12": the current match counted from the newest, and the total.
    /// Empty while nothing is searched for.
    pub fn counter(&self) -> String {
        if self.text().is_empty() {
            return String::new();
        }
        let n = self.found.matches.len();
        match self.found.current {
            Some(i) => format!("{}/{n}", n - i),
            None => "No matches".into(),
        }
    }
}

/// Lines of the prompts in `marks` (as `Terminal::semantic_marks` gives
/// them), oldest first. Where the shell marks prompt starts (OSC 133 A)
/// those are the prompts; otherwise each command end (OSC 133 D, sent just
/// before the next prompt is drawn) stands for the prompt that follows it.
pub fn prompt_lines(marks: &[(i32, SemanticMark)]) -> Vec<i32> {
    let starts: Vec<i32> = marks
        .iter()
        .filter(|(_, m)| *m == SemanticMark::PromptStart)
        .map(|&(line, _)| line)
        .collect();
    if !starts.is_empty() {
        return starts;
    }
    marks
        .iter()
        .filter(|(_, m)| matches!(m, SemanticMark::CommandEnd(_)))
        .map(|&(line, _)| line)
        .collect()
}

/// The prompt to jump to from a view whose top is at `top`: the nearest
/// one above it (`up`) or below it. `prompts` are lines, oldest first.
pub fn prompt_target(prompts: &[i32], top: i32, up: bool) -> Option<i32> {
    if up {
        prompts.iter().rev().find(|&&line| line < top).copied()
    } else {
        prompts.iter().find(|&&line| line > top).copied()
    }
}

/// The display offset that shows the previous (`up`) or next prompt at the
/// top of the view, if there is one to go to.
pub fn prompt_offset(term: &Terminal, up: bool) -> Option<usize> {
    let prompts = prompt_lines(&term.semantic_marks());
    let top = -(term.display_offset() as i32);
    let line = prompt_target(&prompts, top, up)?;
    Some((-line).clamp(0, term.history_len() as i32) as usize)
}

/// What ⌘A selects: whole lines, from the first line with text in the
/// scrollback to the last one on the screen. `None` when there is no text.
pub fn select_all_range(term: &Terminal) -> Option<(Point, Point)> {
    let has_text = |line: &i32| term.row(*line).is_some_and(|r| r.content_len() > 0);
    let lines = -(term.history_len() as i32)..term.lines() as i32;
    let first = lines.clone().find(has_text)?;
    let last = lines.rev().find(has_text)?;
    Some((Point::new(first, 0), Point::new(last, term.cols().saturating_sub(1))))
}

/// Canonical decompositions (marks in canonical order) of the precomposed
/// letters in Latin-1, Latin Extended-A and -B, Greek, Cyrillic and Latin
/// Extended Additional, sorted for binary search.
const DECOMPOSED: &[(char, &str)] = &[
    ('\u{c0}', "A\u{300}"), ('\u{c1}', "A\u{301}"), ('\u{c2}', "A\u{302}"), ('\u{c3}', "A\u{303}"),
    ('\u{c4}', "A\u{308}"), ('\u{c5}', "A\u{30a}"), ('\u{c7}', "C\u{327}"), ('\u{c8}', "E\u{300}"),
    ('\u{c9}', "E\u{301}"), ('\u{ca}', "E\u{302}"), ('\u{cb}', "E\u{308}"), ('\u{cc}', "I\u{300}"),
    ('\u{cd}', "I\u{301}"), ('\u{ce}', "I\u{302}"), ('\u{cf}', "I\u{308}"), ('\u{d1}', "N\u{303}"),
    ('\u{d2}', "O\u{300}"), ('\u{d3}', "O\u{301}"), ('\u{d4}', "O\u{302}"), ('\u{d5}', "O\u{303}"),
    ('\u{d6}', "O\u{308}"), ('\u{d9}', "U\u{300}"), ('\u{da}', "U\u{301}"), ('\u{db}', "U\u{302}"),
    ('\u{dc}', "U\u{308}"), ('\u{dd}', "Y\u{301}"), ('\u{e0}', "a\u{300}"), ('\u{e1}', "a\u{301}"),
    ('\u{e2}', "a\u{302}"), ('\u{e3}', "a\u{303}"), ('\u{e4}', "a\u{308}"), ('\u{e5}', "a\u{30a}"),
    ('\u{e7}', "c\u{327}"), ('\u{e8}', "e\u{300}"), ('\u{e9}', "e\u{301}"), ('\u{ea}', "e\u{302}"),
    ('\u{eb}', "e\u{308}"), ('\u{ec}', "i\u{300}"), ('\u{ed}', "i\u{301}"), ('\u{ee}', "i\u{302}"),
    ('\u{ef}', "i\u{308}"), ('\u{f1}', "n\u{303}"), ('\u{f2}', "o\u{300}"), ('\u{f3}', "o\u{301}"),
    ('\u{f4}', "o\u{302}"), ('\u{f5}', "o\u{303}"), ('\u{f6}', "o\u{308}"), ('\u{f9}', "u\u{300}"),
    ('\u{fa}', "u\u{301}"), ('\u{fb}', "u\u{302}"), ('\u{fc}', "u\u{308}"), ('\u{fd}', "y\u{301}"),
    ('\u{ff}', "y\u{308}"), ('\u{100}', "A\u{304}"), ('\u{101}', "a\u{304}"), ('\u{102}', "A\u{306}"),
    ('\u{103}', "a\u{306}"), ('\u{104}', "A\u{328}"), ('\u{105}', "a\u{328}"), ('\u{106}', "C\u{301}"),
    ('\u{107}', "c\u{301}"), ('\u{108}', "C\u{302}"), ('\u{109}', "c\u{302}"), ('\u{10a}', "C\u{307}"),
    ('\u{10b}', "c\u{307}"), ('\u{10c}', "C\u{30c}"), ('\u{10d}', "c\u{30c}"), ('\u{10e}', "D\u{30c}"),
    ('\u{10f}', "d\u{30c}"), ('\u{112}', "E\u{304}"), ('\u{113}', "e\u{304}"), ('\u{114}', "E\u{306}"),
    ('\u{115}', "e\u{306}"), ('\u{116}', "E\u{307}"), ('\u{117}', "e\u{307}"), ('\u{118}', "E\u{328}"),
    ('\u{119}', "e\u{328}"), ('\u{11a}', "E\u{30c}"), ('\u{11b}', "e\u{30c}"), ('\u{11c}', "G\u{302}"),
    ('\u{11d}', "g\u{302}"), ('\u{11e}', "G\u{306}"), ('\u{11f}', "g\u{306}"), ('\u{120}', "G\u{307}"),
    ('\u{121}', "g\u{307}"), ('\u{122}', "G\u{327}"), ('\u{123}', "g\u{327}"), ('\u{124}', "H\u{302}"),
    ('\u{125}', "h\u{302}"), ('\u{128}', "I\u{303}"), ('\u{129}', "i\u{303}"), ('\u{12a}', "I\u{304}"),
    ('\u{12b}', "i\u{304}"), ('\u{12c}', "I\u{306}"), ('\u{12d}', "i\u{306}"), ('\u{12e}', "I\u{328}"),
    ('\u{12f}', "i\u{328}"), ('\u{130}', "I\u{307}"), ('\u{134}', "J\u{302}"), ('\u{135}', "j\u{302}"),
    ('\u{136}', "K\u{327}"), ('\u{137}', "k\u{327}"), ('\u{139}', "L\u{301}"), ('\u{13a}', "l\u{301}"),
    ('\u{13b}', "L\u{327}"), ('\u{13c}', "l\u{327}"), ('\u{13d}', "L\u{30c}"), ('\u{13e}', "l\u{30c}"),
    ('\u{143}', "N\u{301}"), ('\u{144}', "n\u{301}"), ('\u{145}', "N\u{327}"), ('\u{146}', "n\u{327}"),
    ('\u{147}', "N\u{30c}"), ('\u{148}', "n\u{30c}"), ('\u{14c}', "O\u{304}"), ('\u{14d}', "o\u{304}"),
    ('\u{14e}', "O\u{306}"), ('\u{14f}', "o\u{306}"), ('\u{150}', "O\u{30b}"), ('\u{151}', "o\u{30b}"),
    ('\u{154}', "R\u{301}"), ('\u{155}', "r\u{301}"), ('\u{156}', "R\u{327}"), ('\u{157}', "r\u{327}"),
    ('\u{158}', "R\u{30c}"), ('\u{159}', "r\u{30c}"), ('\u{15a}', "S\u{301}"), ('\u{15b}', "s\u{301}"),
    ('\u{15c}', "S\u{302}"), ('\u{15d}', "s\u{302}"), ('\u{15e}', "S\u{327}"), ('\u{15f}', "s\u{327}"),
    ('\u{160}', "S\u{30c}"), ('\u{161}', "s\u{30c}"), ('\u{162}', "T\u{327}"), ('\u{163}', "t\u{327}"),
    ('\u{164}', "T\u{30c}"), ('\u{165}', "t\u{30c}"), ('\u{168}', "U\u{303}"), ('\u{169}', "u\u{303}"),
    ('\u{16a}', "U\u{304}"), ('\u{16b}', "u\u{304}"), ('\u{16c}', "U\u{306}"), ('\u{16d}', "u\u{306}"),
    ('\u{16e}', "U\u{30a}"), ('\u{16f}', "u\u{30a}"), ('\u{170}', "U\u{30b}"), ('\u{171}', "u\u{30b}"),
    ('\u{172}', "U\u{328}"), ('\u{173}', "u\u{328}"), ('\u{174}', "W\u{302}"), ('\u{175}', "w\u{302}"),
    ('\u{176}', "Y\u{302}"), ('\u{177}', "y\u{302}"), ('\u{178}', "Y\u{308}"), ('\u{179}', "Z\u{301}"),
    ('\u{17a}', "z\u{301}"), ('\u{17b}', "Z\u{307}"), ('\u{17c}', "z\u{307}"), ('\u{17d}', "Z\u{30c}"),
    ('\u{17e}', "z\u{30c}"), ('\u{1a0}', "O\u{31b}"), ('\u{1a1}', "o\u{31b}"), ('\u{1af}', "U\u{31b}"),
    ('\u{1b0}', "u\u{31b}"), ('\u{1cd}', "A\u{30c}"), ('\u{1ce}', "a\u{30c}"), ('\u{1cf}', "I\u{30c}"),
    ('\u{1d0}', "i\u{30c}"), ('\u{1d1}', "O\u{30c}"), ('\u{1d2}', "o\u{30c}"), ('\u{1d3}', "U\u{30c}"),
    ('\u{1d4}', "u\u{30c}"), ('\u{1d5}', "U\u{308}\u{304}"), ('\u{1d6}', "u\u{308}\u{304}"), ('\u{1d7}', "U\u{308}\u{301}"),
    ('\u{1d8}', "u\u{308}\u{301}"), ('\u{1d9}', "U\u{308}\u{30c}"), ('\u{1da}', "u\u{308}\u{30c}"), ('\u{1db}', "U\u{308}\u{300}"),
    ('\u{1dc}', "u\u{308}\u{300}"), ('\u{1de}', "A\u{308}\u{304}"), ('\u{1df}', "a\u{308}\u{304}"), ('\u{1e0}', "A\u{307}\u{304}"),
    ('\u{1e1}', "a\u{307}\u{304}"), ('\u{1e2}', "\u{c6}\u{304}"), ('\u{1e3}', "\u{e6}\u{304}"), ('\u{1e6}', "G\u{30c}"),
    ('\u{1e7}', "g\u{30c}"), ('\u{1e8}', "K\u{30c}"), ('\u{1e9}', "k\u{30c}"), ('\u{1ea}', "O\u{328}"),
    ('\u{1eb}', "o\u{328}"), ('\u{1ec}', "O\u{328}\u{304}"), ('\u{1ed}', "o\u{328}\u{304}"), ('\u{1ee}', "\u{1b7}\u{30c}"),
    ('\u{1ef}', "\u{292}\u{30c}"), ('\u{1f0}', "j\u{30c}"), ('\u{1f4}', "G\u{301}"), ('\u{1f5}', "g\u{301}"),
    ('\u{1f8}', "N\u{300}"), ('\u{1f9}', "n\u{300}"), ('\u{1fa}', "A\u{30a}\u{301}"), ('\u{1fb}', "a\u{30a}\u{301}"),
    ('\u{1fc}', "\u{c6}\u{301}"), ('\u{1fd}', "\u{e6}\u{301}"), ('\u{1fe}', "\u{d8}\u{301}"), ('\u{1ff}', "\u{f8}\u{301}"),
    ('\u{200}', "A\u{30f}"), ('\u{201}', "a\u{30f}"), ('\u{202}', "A\u{311}"), ('\u{203}', "a\u{311}"),
    ('\u{204}', "E\u{30f}"), ('\u{205}', "e\u{30f}"), ('\u{206}', "E\u{311}"), ('\u{207}', "e\u{311}"),
    ('\u{208}', "I\u{30f}"), ('\u{209}', "i\u{30f}"), ('\u{20a}', "I\u{311}"), ('\u{20b}', "i\u{311}"),
    ('\u{20c}', "O\u{30f}"), ('\u{20d}', "o\u{30f}"), ('\u{20e}', "O\u{311}"), ('\u{20f}', "o\u{311}"),
    ('\u{210}', "R\u{30f}"), ('\u{211}', "r\u{30f}"), ('\u{212}', "R\u{311}"), ('\u{213}', "r\u{311}"),
    ('\u{214}', "U\u{30f}"), ('\u{215}', "u\u{30f}"), ('\u{216}', "U\u{311}"), ('\u{217}', "u\u{311}"),
    ('\u{218}', "S\u{326}"), ('\u{219}', "s\u{326}"), ('\u{21a}', "T\u{326}"), ('\u{21b}', "t\u{326}"),
    ('\u{21e}', "H\u{30c}"), ('\u{21f}', "h\u{30c}"), ('\u{226}', "A\u{307}"), ('\u{227}', "a\u{307}"),
    ('\u{228}', "E\u{327}"), ('\u{229}', "e\u{327}"), ('\u{22a}', "O\u{308}\u{304}"), ('\u{22b}', "o\u{308}\u{304}"),
    ('\u{22c}', "O\u{303}\u{304}"), ('\u{22d}', "o\u{303}\u{304}"), ('\u{22e}', "O\u{307}"), ('\u{22f}', "o\u{307}"),
    ('\u{230}', "O\u{307}\u{304}"), ('\u{231}', "o\u{307}\u{304}"), ('\u{232}', "Y\u{304}"), ('\u{233}', "y\u{304}"),
    ('\u{374}', "\u{2b9}"), ('\u{37e}', "\u{3b}"), ('\u{385}', "\u{a8}\u{301}"), ('\u{386}', "\u{391}\u{301}"),
    ('\u{387}', "\u{b7}"), ('\u{388}', "\u{395}\u{301}"), ('\u{389}', "\u{397}\u{301}"), ('\u{38a}', "\u{399}\u{301}"),
    ('\u{38c}', "\u{39f}\u{301}"), ('\u{38e}', "\u{3a5}\u{301}"), ('\u{38f}', "\u{3a9}\u{301}"), ('\u{390}', "\u{3b9}\u{308}\u{301}"),
    ('\u{3aa}', "\u{399}\u{308}"), ('\u{3ab}', "\u{3a5}\u{308}"), ('\u{3ac}', "\u{3b1}\u{301}"), ('\u{3ad}', "\u{3b5}\u{301}"),
    ('\u{3ae}', "\u{3b7}\u{301}"), ('\u{3af}', "\u{3b9}\u{301}"), ('\u{3b0}', "\u{3c5}\u{308}\u{301}"), ('\u{3ca}', "\u{3b9}\u{308}"),
    ('\u{3cb}', "\u{3c5}\u{308}"), ('\u{3cc}', "\u{3bf}\u{301}"), ('\u{3cd}', "\u{3c5}\u{301}"), ('\u{3ce}', "\u{3c9}\u{301}"),
    ('\u{3d3}', "\u{3d2}\u{301}"), ('\u{3d4}', "\u{3d2}\u{308}"), ('\u{400}', "\u{415}\u{300}"), ('\u{401}', "\u{415}\u{308}"),
    ('\u{403}', "\u{413}\u{301}"), ('\u{407}', "\u{406}\u{308}"), ('\u{40c}', "\u{41a}\u{301}"), ('\u{40d}', "\u{418}\u{300}"),
    ('\u{40e}', "\u{423}\u{306}"), ('\u{419}', "\u{418}\u{306}"), ('\u{439}', "\u{438}\u{306}"), ('\u{450}', "\u{435}\u{300}"),
    ('\u{451}', "\u{435}\u{308}"), ('\u{453}', "\u{433}\u{301}"), ('\u{457}', "\u{456}\u{308}"), ('\u{45c}', "\u{43a}\u{301}"),
    ('\u{45d}', "\u{438}\u{300}"), ('\u{45e}', "\u{443}\u{306}"), ('\u{476}', "\u{474}\u{30f}"), ('\u{477}', "\u{475}\u{30f}"),
    ('\u{4c1}', "\u{416}\u{306}"), ('\u{4c2}', "\u{436}\u{306}"), ('\u{4d0}', "\u{410}\u{306}"), ('\u{4d1}', "\u{430}\u{306}"),
    ('\u{4d2}', "\u{410}\u{308}"), ('\u{4d3}', "\u{430}\u{308}"), ('\u{4d6}', "\u{415}\u{306}"), ('\u{4d7}', "\u{435}\u{306}"),
    ('\u{4da}', "\u{4d8}\u{308}"), ('\u{4db}', "\u{4d9}\u{308}"), ('\u{4dc}', "\u{416}\u{308}"), ('\u{4dd}', "\u{436}\u{308}"),
    ('\u{4de}', "\u{417}\u{308}"), ('\u{4df}', "\u{437}\u{308}"), ('\u{4e2}', "\u{418}\u{304}"), ('\u{4e3}', "\u{438}\u{304}"),
    ('\u{4e4}', "\u{418}\u{308}"), ('\u{4e5}', "\u{438}\u{308}"), ('\u{4e6}', "\u{41e}\u{308}"), ('\u{4e7}', "\u{43e}\u{308}"),
    ('\u{4ea}', "\u{4e8}\u{308}"), ('\u{4eb}', "\u{4e9}\u{308}"), ('\u{4ec}', "\u{42d}\u{308}"), ('\u{4ed}', "\u{44d}\u{308}"),
    ('\u{4ee}', "\u{423}\u{304}"), ('\u{4ef}', "\u{443}\u{304}"), ('\u{4f0}', "\u{423}\u{308}"), ('\u{4f1}', "\u{443}\u{308}"),
    ('\u{4f2}', "\u{423}\u{30b}"), ('\u{4f3}', "\u{443}\u{30b}"), ('\u{4f4}', "\u{427}\u{308}"), ('\u{4f5}', "\u{447}\u{308}"),
    ('\u{4f8}', "\u{42b}\u{308}"), ('\u{4f9}', "\u{44b}\u{308}"), ('\u{1e00}', "A\u{325}"), ('\u{1e01}', "a\u{325}"),
    ('\u{1e02}', "B\u{307}"), ('\u{1e03}', "b\u{307}"), ('\u{1e04}', "B\u{323}"), ('\u{1e05}', "b\u{323}"),
    ('\u{1e06}', "B\u{331}"), ('\u{1e07}', "b\u{331}"), ('\u{1e08}', "C\u{327}\u{301}"), ('\u{1e09}', "c\u{327}\u{301}"),
    ('\u{1e0a}', "D\u{307}"), ('\u{1e0b}', "d\u{307}"), ('\u{1e0c}', "D\u{323}"), ('\u{1e0d}', "d\u{323}"),
    ('\u{1e0e}', "D\u{331}"), ('\u{1e0f}', "d\u{331}"), ('\u{1e10}', "D\u{327}"), ('\u{1e11}', "d\u{327}"),
    ('\u{1e12}', "D\u{32d}"), ('\u{1e13}', "d\u{32d}"), ('\u{1e14}', "E\u{304}\u{300}"), ('\u{1e15}', "e\u{304}\u{300}"),
    ('\u{1e16}', "E\u{304}\u{301}"), ('\u{1e17}', "e\u{304}\u{301}"), ('\u{1e18}', "E\u{32d}"), ('\u{1e19}', "e\u{32d}"),
    ('\u{1e1a}', "E\u{330}"), ('\u{1e1b}', "e\u{330}"), ('\u{1e1c}', "E\u{327}\u{306}"), ('\u{1e1d}', "e\u{327}\u{306}"),
    ('\u{1e1e}', "F\u{307}"), ('\u{1e1f}', "f\u{307}"), ('\u{1e20}', "G\u{304}"), ('\u{1e21}', "g\u{304}"),
    ('\u{1e22}', "H\u{307}"), ('\u{1e23}', "h\u{307}"), ('\u{1e24}', "H\u{323}"), ('\u{1e25}', "h\u{323}"),
    ('\u{1e26}', "H\u{308}"), ('\u{1e27}', "h\u{308}"), ('\u{1e28}', "H\u{327}"), ('\u{1e29}', "h\u{327}"),
    ('\u{1e2a}', "H\u{32e}"), ('\u{1e2b}', "h\u{32e}"), ('\u{1e2c}', "I\u{330}"), ('\u{1e2d}', "i\u{330}"),
    ('\u{1e2e}', "I\u{308}\u{301}"), ('\u{1e2f}', "i\u{308}\u{301}"), ('\u{1e30}', "K\u{301}"), ('\u{1e31}', "k\u{301}"),
    ('\u{1e32}', "K\u{323}"), ('\u{1e33}', "k\u{323}"), ('\u{1e34}', "K\u{331}"), ('\u{1e35}', "k\u{331}"),
    ('\u{1e36}', "L\u{323}"), ('\u{1e37}', "l\u{323}"), ('\u{1e38}', "L\u{323}\u{304}"), ('\u{1e39}', "l\u{323}\u{304}"),
    ('\u{1e3a}', "L\u{331}"), ('\u{1e3b}', "l\u{331}"), ('\u{1e3c}', "L\u{32d}"), ('\u{1e3d}', "l\u{32d}"),
    ('\u{1e3e}', "M\u{301}"), ('\u{1e3f}', "m\u{301}"), ('\u{1e40}', "M\u{307}"), ('\u{1e41}', "m\u{307}"),
    ('\u{1e42}', "M\u{323}"), ('\u{1e43}', "m\u{323}"), ('\u{1e44}', "N\u{307}"), ('\u{1e45}', "n\u{307}"),
    ('\u{1e46}', "N\u{323}"), ('\u{1e47}', "n\u{323}"), ('\u{1e48}', "N\u{331}"), ('\u{1e49}', "n\u{331}"),
    ('\u{1e4a}', "N\u{32d}"), ('\u{1e4b}', "n\u{32d}"), ('\u{1e4c}', "O\u{303}\u{301}"), ('\u{1e4d}', "o\u{303}\u{301}"),
    ('\u{1e4e}', "O\u{303}\u{308}"), ('\u{1e4f}', "o\u{303}\u{308}"), ('\u{1e50}', "O\u{304}\u{300}"), ('\u{1e51}', "o\u{304}\u{300}"),
    ('\u{1e52}', "O\u{304}\u{301}"), ('\u{1e53}', "o\u{304}\u{301}"), ('\u{1e54}', "P\u{301}"), ('\u{1e55}', "p\u{301}"),
    ('\u{1e56}', "P\u{307}"), ('\u{1e57}', "p\u{307}"), ('\u{1e58}', "R\u{307}"), ('\u{1e59}', "r\u{307}"),
    ('\u{1e5a}', "R\u{323}"), ('\u{1e5b}', "r\u{323}"), ('\u{1e5c}', "R\u{323}\u{304}"), ('\u{1e5d}', "r\u{323}\u{304}"),
    ('\u{1e5e}', "R\u{331}"), ('\u{1e5f}', "r\u{331}"), ('\u{1e60}', "S\u{307}"), ('\u{1e61}', "s\u{307}"),
    ('\u{1e62}', "S\u{323}"), ('\u{1e63}', "s\u{323}"), ('\u{1e64}', "S\u{301}\u{307}"), ('\u{1e65}', "s\u{301}\u{307}"),
    ('\u{1e66}', "S\u{30c}\u{307}"), ('\u{1e67}', "s\u{30c}\u{307}"), ('\u{1e68}', "S\u{323}\u{307}"), ('\u{1e69}', "s\u{323}\u{307}"),
    ('\u{1e6a}', "T\u{307}"), ('\u{1e6b}', "t\u{307}"), ('\u{1e6c}', "T\u{323}"), ('\u{1e6d}', "t\u{323}"),
    ('\u{1e6e}', "T\u{331}"), ('\u{1e6f}', "t\u{331}"), ('\u{1e70}', "T\u{32d}"), ('\u{1e71}', "t\u{32d}"),
    ('\u{1e72}', "U\u{324}"), ('\u{1e73}', "u\u{324}"), ('\u{1e74}', "U\u{330}"), ('\u{1e75}', "u\u{330}"),
    ('\u{1e76}', "U\u{32d}"), ('\u{1e77}', "u\u{32d}"), ('\u{1e78}', "U\u{303}\u{301}"), ('\u{1e79}', "u\u{303}\u{301}"),
    ('\u{1e7a}', "U\u{304}\u{308}"), ('\u{1e7b}', "u\u{304}\u{308}"), ('\u{1e7c}', "V\u{303}"), ('\u{1e7d}', "v\u{303}"),
    ('\u{1e7e}', "V\u{323}"), ('\u{1e7f}', "v\u{323}"), ('\u{1e80}', "W\u{300}"), ('\u{1e81}', "w\u{300}"),
    ('\u{1e82}', "W\u{301}"), ('\u{1e83}', "w\u{301}"), ('\u{1e84}', "W\u{308}"), ('\u{1e85}', "w\u{308}"),
    ('\u{1e86}', "W\u{307}"), ('\u{1e87}', "w\u{307}"), ('\u{1e88}', "W\u{323}"), ('\u{1e89}', "w\u{323}"),
    ('\u{1e8a}', "X\u{307}"), ('\u{1e8b}', "x\u{307}"), ('\u{1e8c}', "X\u{308}"), ('\u{1e8d}', "x\u{308}"),
    ('\u{1e8e}', "Y\u{307}"), ('\u{1e8f}', "y\u{307}"), ('\u{1e90}', "Z\u{302}"), ('\u{1e91}', "z\u{302}"),
    ('\u{1e92}', "Z\u{323}"), ('\u{1e93}', "z\u{323}"), ('\u{1e94}', "Z\u{331}"), ('\u{1e95}', "z\u{331}"),
    ('\u{1e96}', "h\u{331}"), ('\u{1e97}', "t\u{308}"), ('\u{1e98}', "w\u{30a}"), ('\u{1e99}', "y\u{30a}"),
    ('\u{1e9b}', "\u{17f}\u{307}"), ('\u{1ea0}', "A\u{323}"), ('\u{1ea1}', "a\u{323}"), ('\u{1ea2}', "A\u{309}"),
    ('\u{1ea3}', "a\u{309}"), ('\u{1ea4}', "A\u{302}\u{301}"), ('\u{1ea5}', "a\u{302}\u{301}"), ('\u{1ea6}', "A\u{302}\u{300}"),
    ('\u{1ea7}', "a\u{302}\u{300}"), ('\u{1ea8}', "A\u{302}\u{309}"), ('\u{1ea9}', "a\u{302}\u{309}"), ('\u{1eaa}', "A\u{302}\u{303}"),
    ('\u{1eab}', "a\u{302}\u{303}"), ('\u{1eac}', "A\u{323}\u{302}"), ('\u{1ead}', "a\u{323}\u{302}"), ('\u{1eae}', "A\u{306}\u{301}"),
    ('\u{1eaf}', "a\u{306}\u{301}"), ('\u{1eb0}', "A\u{306}\u{300}"), ('\u{1eb1}', "a\u{306}\u{300}"), ('\u{1eb2}', "A\u{306}\u{309}"),
    ('\u{1eb3}', "a\u{306}\u{309}"), ('\u{1eb4}', "A\u{306}\u{303}"), ('\u{1eb5}', "a\u{306}\u{303}"), ('\u{1eb6}', "A\u{323}\u{306}"),
    ('\u{1eb7}', "a\u{323}\u{306}"), ('\u{1eb8}', "E\u{323}"), ('\u{1eb9}', "e\u{323}"), ('\u{1eba}', "E\u{309}"),
    ('\u{1ebb}', "e\u{309}"), ('\u{1ebc}', "E\u{303}"), ('\u{1ebd}', "e\u{303}"), ('\u{1ebe}', "E\u{302}\u{301}"),
    ('\u{1ebf}', "e\u{302}\u{301}"), ('\u{1ec0}', "E\u{302}\u{300}"), ('\u{1ec1}', "e\u{302}\u{300}"), ('\u{1ec2}', "E\u{302}\u{309}"),
    ('\u{1ec3}', "e\u{302}\u{309}"), ('\u{1ec4}', "E\u{302}\u{303}"), ('\u{1ec5}', "e\u{302}\u{303}"), ('\u{1ec6}', "E\u{323}\u{302}"),
    ('\u{1ec7}', "e\u{323}\u{302}"), ('\u{1ec8}', "I\u{309}"), ('\u{1ec9}', "i\u{309}"), ('\u{1eca}', "I\u{323}"),
    ('\u{1ecb}', "i\u{323}"), ('\u{1ecc}', "O\u{323}"), ('\u{1ecd}', "o\u{323}"), ('\u{1ece}', "O\u{309}"),
    ('\u{1ecf}', "o\u{309}"), ('\u{1ed0}', "O\u{302}\u{301}"), ('\u{1ed1}', "o\u{302}\u{301}"), ('\u{1ed2}', "O\u{302}\u{300}"),
    ('\u{1ed3}', "o\u{302}\u{300}"), ('\u{1ed4}', "O\u{302}\u{309}"), ('\u{1ed5}', "o\u{302}\u{309}"), ('\u{1ed6}', "O\u{302}\u{303}"),
    ('\u{1ed7}', "o\u{302}\u{303}"), ('\u{1ed8}', "O\u{323}\u{302}"), ('\u{1ed9}', "o\u{323}\u{302}"), ('\u{1eda}', "O\u{31b}\u{301}"),
    ('\u{1edb}', "o\u{31b}\u{301}"), ('\u{1edc}', "O\u{31b}\u{300}"), ('\u{1edd}', "o\u{31b}\u{300}"), ('\u{1ede}', "O\u{31b}\u{309}"),
    ('\u{1edf}', "o\u{31b}\u{309}"), ('\u{1ee0}', "O\u{31b}\u{303}"), ('\u{1ee1}', "o\u{31b}\u{303}"), ('\u{1ee2}', "O\u{31b}\u{323}"),
    ('\u{1ee3}', "o\u{31b}\u{323}"), ('\u{1ee4}', "U\u{323}"), ('\u{1ee5}', "u\u{323}"), ('\u{1ee6}', "U\u{309}"),
    ('\u{1ee7}', "u\u{309}"), ('\u{1ee8}', "U\u{31b}\u{301}"), ('\u{1ee9}', "u\u{31b}\u{301}"), ('\u{1eea}', "U\u{31b}\u{300}"),
    ('\u{1eeb}', "u\u{31b}\u{300}"), ('\u{1eec}', "U\u{31b}\u{309}"), ('\u{1eed}', "u\u{31b}\u{309}"), ('\u{1eee}', "U\u{31b}\u{303}"),
    ('\u{1eef}', "u\u{31b}\u{303}"), ('\u{1ef0}', "U\u{31b}\u{323}"), ('\u{1ef1}', "u\u{31b}\u{323}"), ('\u{1ef2}', "Y\u{300}"),
    ('\u{1ef3}', "y\u{300}"), ('\u{1ef4}', "Y\u{323}"), ('\u{1ef5}', "y\u{323}"), ('\u{1ef6}', "Y\u{309}"),
    ('\u{1ef7}', "y\u{309}"), ('\u{1ef8}', "Y\u{303}"), ('\u{1ef9}', "y\u{303}"),
];

/// Canonical combining classes of U+0300..U+036F.
const COMBINING_CLASS: [u8; 112] = [
    230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230,
    230, 230, 230, 230, 230, 232, 220, 220, 220, 220, 232, 216, 220, 220, 220, 220,
    220, 202, 202, 220, 220, 220, 220, 202, 202, 220, 220, 220, 220, 220, 220, 220,
    220, 220, 220, 220, 1, 1, 1, 1, 1, 220, 220, 220, 220, 230, 230, 230,
    230, 230, 230, 230, 230, 240, 230, 220, 220, 220, 230, 230, 230, 220, 220, 0,
    230, 230, 230, 220, 220, 220, 220, 230, 232, 220, 220, 230, 233, 234, 234, 233,
    234, 234, 233, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230, 230,
];

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_vt::{Config, Scroll};

    fn term(cols: usize, lines: usize, text: &str) -> Terminal {
        let mut t = Terminal::new(cols, lines, Config::default());
        t.advance(text.as_bytes());
        t
    }

    fn spans(t: &Terminal, query: &str) -> Vec<((i32, usize), (i32, usize))> {
        find_matches(t, query)
            .into_iter()
            .map(|m| ((t.line_of_abs(m.start.0), m.start.1), (t.line_of_abs(m.end.0), m.end.1)))
            .collect()
    }

    #[test]
    fn finds_every_match_ignoring_case() {
        let t = term(20, 4, "Foo bar FOO\r\nfoofoo\r\nnone");
        assert_eq!(
            spans(&t, "foo"),
            vec![((0, 0), (0, 2)), ((0, 8), (0, 10)), ((1, 0), (1, 2)), ((1, 3), (1, 5))]
        );
        assert_eq!(spans(&t, "BAR"), vec![((0, 4), (0, 6))]);
        assert!(spans(&t, "").is_empty());
        assert!(spans(&t, "zzz").is_empty());
        // Matches do not overlap.
        let t = term(20, 2, "aaaa");
        assert_eq!(spans(&t, "aa"), vec![((0, 0), (0, 1)), ((0, 2), (0, 3))]);
        // Non-ASCII letters fold too.
        let t = term(20, 2, "Ärger ÄRGER");
        assert_eq!(spans(&t, "ärger").len(), 2);
    }

    #[test]
    fn finds_matches_across_wraps_in_scrollback_and_after_wide_chars() {
        // "hello" wraps after "hel"; then enough lines to push it into history.
        let mut t = term(8, 3, "12345hello\r\n");
        t.advance(b"a\r\nb\r\nc\r\n");
        assert!(t.history_len() > 0);
        assert_eq!(spans(&t, "hello"), vec![((-3, 5), (-2, 1))]);
        // A wide character takes two cells; the match after it is placed right.
        let t = term(20, 2, "日本 go");
        assert_eq!(spans(&t, "本 g"), vec![((0, 2), (0, 5))]);
        assert_eq!(spans(&t, "日"), vec![((0, 0), (0, 1))]);
    }

    #[test]
    fn text_copied_from_the_pane_finds_itself() {
        let t = term(30, 2, "cafe\u{301} \u{2764}\u{fe0f} a\tb\r\n");
        // Decomposed in the pane: found typed either way, in any case.
        assert_eq!(spans(&t, "café"), vec![((0, 0), (0, 3))]);
        assert_eq!(spans(&t, "cafe\u{301}"), vec![((0, 0), (0, 3))]);
        assert_eq!(spans(&t, "CAFÉ"), vec![((0, 0), (0, 3))]);
        // Not a match for part of a cell.
        assert!(spans(&t, "cafe").is_empty());
        assert!(spans(&t, "\u{301}").is_empty());
        // The emoji with or without its variation selector.
        let heart = spans(&t, "\u{2764}\u{fe0f}");
        assert_eq!(heart.len(), 1);
        assert_eq!(spans(&t, "\u{2764}"), heart);
        assert_eq!(spans(&t, "é \u{2764}").len(), 1);
        // A tab and the blanks it skipped read as one space, as copied.
        let tab = spans(&t, "a b");
        assert_eq!(tab.len(), 1);
        assert_eq!(spans(&t, "a\tb"), tab);
        let mut f = FindState::new(1);
        f.push("a\tb");
        assert_eq!(f.query, "a b");
        // Precomposed in the pane, found decomposed; marks in either order.
        let t = term(20, 2, "Café vi\u{1ec7}t");
        assert_eq!(spans(&t, "cafe\u{301}"), vec![((0, 0), (0, 3))]);
        assert!(spans(&t, "caf").len() == 1 && spans(&t, "cafe").is_empty());
        assert_eq!(spans(&t, "vie\u{302}\u{323}t"), vec![((0, 5), (0, 8))]);
        assert_eq!(spans(&t, "vie\u{323}\u{302}t"), vec![((0, 5), (0, 8))]);
        assert_eq!(spans(&t, "vi\u{ea}\u{323}t"), vec![((0, 5), (0, 8))]);
        // Wide characters with marks still map to both their cells.
        let t = term(20, 2, "x\u{65e5}\u{301}y");
        assert_eq!(spans(&t, "\u{65e5}\u{301}y"), vec![((0, 1), (0, 3))]);
    }

    /// Searching only what changed gives what a full search gives.
    #[test]
    fn refresh_after_output_matches_a_full_search() {
        let config = Config { scrollback: 30, ..Config::default() };
        let mut t = Terminal::new(12, 5, config);
        let mut f = FindState::new(1);
        f.push("needle");
        let check = |f: &mut FindState, t: &Terminal, what: &str| {
            f.stale = true;
            f.refresh(t);
            assert_eq!(f.found.matches, find_matches(t, "needle"), "{what}");
        };
        check(&mut f, &t, "empty");
        t.advance(b"a needle\r\n");
        check(&mut f, &t, "one line");
        // A match wrapping from the old screen into new rows, and one that
        // starts on the old bottom row.
        t.advance(b"xxxxxxxxxxne");
        check(&mut f, &t, "partial");
        t.advance(b"edle\r\nneedle needle\r\n");
        check(&mut f, &t, "completed across the wrap");
        for i in 0..8 {
            t.advance(format!("{i} needle\r\nfiller\r\n").as_bytes());
            check(&mut f, &t, &format!("scrolled {i}"));
        }
        // The scrollback is full: its oldest rows go, one of them half way
        // through a wrapped line holding a match.
        for i in 0..20 {
            t.advance(format!("{i}: aaaaaaaneedle bneedle\r\n").as_bytes());
            check(&mut f, &t, &format!("trimmed {i}"));
        }
        assert_eq!(t.history_len(), 30);
        t.advance(&b"needle ".repeat(40));
        check(&mut f, &t, "a long wrapped line");
        t.advance(b"\r\n");
        // Resizes reflow every row.
        t.resize(7, 4);
        f.refresh(&t);
        assert_eq!(f.found.matches, find_matches(&t, "needle"), "resized without output");
        t.resize(20, 6);
        check(&mut f, &t, "resized wider");
        // Clearing the screen and the scrollback, the alternate screen.
        t.advance(b"needle\x1b[2J\x1b[Hneedle\r\n");
        check(&mut f, &t, "screen cleared");
        t.advance(b"\x1b[3J");
        check(&mut f, &t, "scrollback cleared");
        t.advance(b"needle\r\n\x1b[?1049hneedle in alt\r\n");
        check(&mut f, &t, "alternate screen");
        t.advance(b"\x1b[?1049l");
        check(&mut f, &t, "back from it");
        t.advance(b"\x1bc");
        check(&mut f, &t, "reset");
        // A line that starts in the scrollback and goes on to the top screen
        // row, which the program then rewrites.
        let mut t = Terminal::new(12, 3, Config::default());
        t.advance(b"xxxxxxxxxxneXXXX\r\n\r\n");
        assert_eq!(t.history_len(), 1);
        let mut f = FindState::new(1);
        f.push("needle");
        check(&mut f, &t, "before the rewrite");
        assert!(f.found.matches.is_empty());
        t.advance(b"\x1b[Hedle");
        check(&mut f, &t, "after the rewrite");
        assert_eq!(f.found.matches.len(), 1);
    }

    /// Output that streams in without newlines (a minified file, a base64
    /// blob) grows one long line, searched as it grows, also once the
    /// scrollback is full and the line's start is dropped with every frame.
    #[test]
    fn refresh_follows_a_long_growing_line() {
        for (query, text) in [("needle", "ab needle needlneedle ne"), ("nan", "banananan"), ("aa", "aaaaa")] {
            let mut t = Terminal::new(12, 5, Config { scrollback: 30, ..Config::default() });
            let mut f = FindState::new(1);
            f.push(query);
            f.refresh(&t);
            t.advance(b"start\r\n");
            let mut sent = 0;
            // Chunks of 1 to 17 bytes, so matches straddle the old screen's
            // top row and the scrollback loses odd numbers of characters.
            let stream: Vec<u8> = text.bytes().cycle().take(3000).collect();
            let mut k = 1;
            while sent < stream.len() {
                let n = (k % 17 + 1).min(stream.len() - sent);
                t.advance(&stream[sent..sent + n]);
                sent += n;
                k += 7;
                f.stale = true;
                f.refresh(&t);
                assert_eq!(f.found.matches, find_matches(&t, query), "{query:?} after {sent} bytes");
            }
            assert_eq!(t.history_len(), 30);
            assert!(!f.found.matches.is_empty());
        }
    }

    /// A reset (`ESC c`) numbers lines from 0 again in a new grid; output
    /// after it can bring the top row back past where it was.
    #[test]
    fn refresh_after_a_reset_and_output() {
        let mut t = Terminal::new(20, 5, Config::default());
        for i in 0..10 {
            t.advance(format!("needle {i}\r\n").as_bytes());
        }
        let mut f = FindState::new(1);
        f.push("needle");
        f.refresh(&t);
        assert_eq!(f.counter(), "1/10");
        t.advance(b"\x1bc");
        for i in 0..10 {
            t.advance(format!("other {i}\r\n").as_bytes());
        }
        f.stale = true;
        f.refresh(&t);
        assert_eq!(f.found.matches, find_matches(&t, "needle"));
        assert_eq!(f.counter(), "No matches");
    }

    /// A wide character written at the start of the top row takes away the
    /// leading spacer that the row above, in the scrollback, may end with.
    #[test]
    fn refresh_after_the_row_above_the_screen_loses_its_leading_spacer() {
        let mut t = Terminal::new(4, 2, Config::default());
        t.advance("abc\u{65e5}\r\nx".as_bytes());
        assert_eq!(t.history_len(), 1);
        let mut f = FindState::new(1);
        f.push(" ");
        f.refresh(&t);
        assert!(f.found.matches.is_empty());
        t.advance("\x1b[H\u{65e5}".as_bytes());
        f.stale = true;
        f.refresh(&t);
        assert_eq!(f.found.matches, find_matches(&t, " "));
        assert_eq!(f.found.matches, vec![Match { start: (0, 3), end: (0, 3) }]);
    }

    /// The blanks a tab covers depend on the tab stops, which a program
    /// can change after the tab was printed.
    #[test]
    fn refresh_after_tab_stops_change() {
        // Clearing every stop (`CSI 3 g`) gives the tab the blanks after
        // column 8; setting one (`ESC H`) or clearing one (`CSI g`) takes
        // blanks away from it or gives them.
        for (text, change) in [
            ("a\t\x1b[3Cb", "\x1b[3g"),
            ("a\tb", "\x1b[1;4H\x1bH"),
            ("a\t\x1b[3Cb", "\x1b[1;9H\x1b[g"),
        ] {
            let mut t = Terminal::new(20, 3, Config::default());
            t.advance(format!("{text}\r\n\r\n\r\n\r\n").as_bytes());
            assert!(t.history_len() > 0);
            let mut f = FindState::new(1);
            f.push("a b");
            f.refresh(&t);
            let before = f.found.matches.clone();
            t.advance(change.as_bytes());
            // Without output, and then with some.
            f.refresh(&t);
            assert_eq!(f.found.matches, find_matches(&t, "a b"), "{change:?}");
            assert_ne!(f.found.matches, before, "{change:?} changes what the tab covers");
            t.advance(b"\x1b[3;1Hx\r\n");
            f.stale = true;
            f.refresh(&t);
            assert_eq!(f.found.matches, find_matches(&t, "a b"), "{change:?} then output");
        }
    }

    #[test]
    fn final_sigma_and_long_s_fold_as_sigma_and_s() {
        let t = term(30, 2, "\u{39f}\u{394}\u{39f}\u{3a3} \u{1e9b} \u{17f} \u{3bf}\u{3b4}\u{3bf}\u{3c2}");
        // Final sigma in the query against capital sigma, and the reverse.
        assert_eq!(spans(&t, "\u{3bf}\u{3b4}\u{3bf}\u{3c2}"), vec![((0, 0), (0, 3)), ((0, 9), (0, 12))]);
        assert_eq!(spans(&t, "\u{39f}\u{394}\u{39f}\u{3a3}"), vec![((0, 0), (0, 3)), ((0, 9), (0, 12))]);
        // Long s with a dot above against s with a dot above, either case.
        assert_eq!(spans(&t, "\u{1e60}"), vec![((0, 5), (0, 5))]);
        assert_eq!(spans(&t, "\u{1e61}"), vec![((0, 5), (0, 5))]);
        assert_eq!(spans(&t, "s\u{307}"), vec![((0, 5), (0, 5))]);
        // Long s against s; not part of the cell with the dot.
        assert_eq!(spans(&t, "S"), vec![((0, 7), (0, 7))]);
        assert_eq!(spans(&t, "\u{17f}"), vec![((0, 7), (0, 7))]);
    }

    #[test]
    fn highlights_per_line() {
        let m = |a: (u64, usize), b: (u64, usize)| Match { start: a, end: b };
        let h = Highlights {
            matches: vec![m((1, 2), (1, 4)), m((1, 8), (2, 1)), m((3, 0), (3, 0))],
            current: Some(1),
        };
        assert_eq!(h.on_line(0, 10).count(), 0);
        assert_eq!(h.on_line(1, 10).collect::<Vec<_>>(), vec![(2, 4, false), (8, 9, true)]);
        assert_eq!(h.on_line(2, 10).collect::<Vec<_>>(), vec![(0, 1, true)]);
        assert_eq!(h.on_line(3, 10).collect::<Vec<_>>(), vec![(0, 0, false)]);
        assert_eq!(h.on_line(4, 10).count(), 0);
    }

    #[test]
    fn steps_through_matches_from_the_bottom_up() {
        let mut t = term(20, 4, "x1\r\nx2\r\nx3");
        let mut f = FindState::new(1);
        assert_eq!(f.counter(), "");
        f.push("x");
        let first = f.refresh(&t).unwrap();
        assert_eq!(first.start, (2, 0));
        assert_eq!(f.counter(), "1/3");
        // Up (older), then wrapping around past the oldest.
        assert_eq!(f.step(true).unwrap().start, (1, 0));
        assert_eq!(f.counter(), "2/3");
        assert_eq!(f.step(true).unwrap().start, (0, 0));
        assert_eq!(f.step(true).unwrap().start, (2, 0));
        assert_eq!(f.step(false).unwrap().start, (0, 0));
        // Unchanged text: nothing to do.
        assert!(f.refresh(&t).is_none());
        // New output: the current match stays, the view is left alone.
        t.advance(b"\r\nx4");
        f.stale = true;
        assert!(f.refresh(&t).is_none());
        assert_eq!(f.current().unwrap().start, (0, 0));
        assert_eq!(f.counter(), "4/4");
        // Typing searches again from the bottom.
        f.push("4");
        assert_eq!(f.refresh(&t).unwrap().start, (3, 0));
        f.push("z");
        assert!(f.refresh(&t).is_none());
        assert_eq!(f.counter(), "No matches");
        assert_eq!(f.step(true), None);
        f.pop();
        assert!(f.refresh(&t).is_some());
    }

    /// ⌫ in the search field deletes a whole emoji, flag or accented letter.
    #[test]
    fn backspace_deletes_whole_clusters() {
        let mut f = FindState::new(1);
        f.push("a👍🏽🇻🇳e\u{301}");
        f.pop();
        assert_eq!(f.query, "a👍🏽🇻🇳");
        f.pop();
        assert_eq!(f.query, "a👍🏽");
        f.pop();
        assert_eq!(f.query, "a");
        f.pop();
        f.pop();
        assert_eq!(f.query, "");
    }

    #[test]
    fn first_match_is_the_newest_in_view() {
        let m = |line| Match { start: (line, 0), end: (line, 0) };
        let all = [m(2), m(5), m(9)];
        assert_eq!(first_current(&all, 9), Some(2));
        assert_eq!(first_current(&all, 6), Some(1));
        assert_eq!(first_current(&all, 1), Some(0));
        assert_eq!(first_current(&[], 4), None);
    }

    #[test]
    fn preedit_is_searched_and_words_delete() {
        let mut f = FindState::new(1);
        f.push("foo bar  ");
        f.preedit = "x".into();
        assert_eq!(f.text(), "foo bar  x");
        f.pop_word();
        assert_eq!(f.query, "foo ");
        f.pop_word();
        assert_eq!(f.query, "");
        f.push("a\r\nb\x1b");
        assert_eq!(f.query, "ab");
    }

    #[test]
    fn reveal_brings_a_line_into_view() {
        let mut t = term(10, 4, &"l\r\n".repeat(20));
        assert_eq!(t.history_len(), 17);
        let at = |t: &Terminal, line: i32| {
            let abs = t.abs_line(line);
            Match { start: (abs, 0), end: (abs, 0) }
        };
        let none = Cover::default();
        // In view: nothing to do.
        assert_eq!(reveal_offset(&t, at(&t, 2), none), None);
        // In the scrollback: shown in the middle of the view.
        let off = reveal_offset(&t, at(&t, -10), none).unwrap();
        assert_eq!(off, 12);
        t.scroll_display(Scroll::Delta(off as i32));
        assert_eq!(reveal_offset(&t, at(&t, -10), none), None);
        // Below the view: clamped to the bottom.
        assert_eq!(reveal_offset(&t, at(&t, 3), none), Some(0));
        // The oldest line: clamped to the top.
        assert_eq!(reveal_offset(&t, Match { start: (0, 0), end: (0, 0) }, none), Some(17));
    }

    #[test]
    fn reveal_treats_rows_under_the_search_field_as_hidden() {
        let mut t = term(40, 10, &"l\r\n".repeat(30));
        t.scroll_display(Scroll::Delta(10));
        let top = -10;
        let on = |line: i32, cols: (usize, usize)| {
            let abs = t.abs_line(line);
            Match { start: (abs, cols.0), end: (abs, cols.1) }
        };
        // The field covers the top two rows from column 20.
        let cover = Cover { rows: 2, col: 20 };
        // Under it: scrolled to the middle of the view.
        let off = reveal_offset(&t, on(top, (25, 27)), cover).unwrap();
        assert_eq!(off, 15);
        assert_eq!(reveal_offset(&t, on(top + 1, (10, 22)), cover), Some(14));
        // Left of it, or below it: in view.
        assert_eq!(reveal_offset(&t, on(top, (0, 19)), cover), None);
        assert_eq!(reveal_offset(&t, on(top + 2, (25, 27)), cover), None);
        // A match that goes on to the next row reaches the right edge.
        let abs = t.abs_line(top);
        assert!(reveal_offset(&t, Match { start: (abs, 0), end: (abs + 1, 3) }, cover).is_some());
        // A view too short to show the middle below the field: the first row
        // below it.
        let mut t = term(40, 3, &"l\r\n".repeat(30));
        t.scroll_display(Scroll::Delta(5));
        let abs = t.abs_line(-5);
        let cover = Cover { rows: 2, col: 0 };
        assert_eq!(reveal_offset(&t, Match { start: (abs, 0), end: (abs, 0) }, cover), Some(7));
        // Geometry: a field 38 px tall at y 10 over a grid at y 14 with
        // 16 px rows covers rows 0 to 2; its left edge, 300 px into the
        // grid of 8 px columns, is in column 37.
        let field = crate::scene::Rect::new(314.0, 10.0, 320.0, 38.0);
        let grid = crate::scene::Rect::new(14.0, 14.0, 640.0, 400.0);
        assert_eq!(Cover::under(field, grid, 8.0, 16.0), Cover { rows: 3, col: 37 });
        assert_eq!(Cover::under(crate::scene::Rect::new(0.0, 0.0, 0.0, 0.0), grid, 8.0, 16.0), Cover::default());
    }

    #[test]
    fn prompts_come_from_starts_or_else_command_ends() {
        use SemanticMark::{CommandEnd, InputStart, OutputStart, PromptStart};
        let marks = [(-9, CommandEnd(Some(0))), (-7, OutputStart), (-4, CommandEnd(Option::None)), (0, CommandEnd(Some(1)))];
        assert_eq!(prompt_lines(&marks), vec![-9, -4, 0]);
        let marks = [(-9, PromptStart), (-8, CommandEnd(Some(0))), (-3, PromptStart), (-2, InputStart)];
        assert_eq!(prompt_lines(&marks), vec![-9, -3]);
        assert!(prompt_lines(&[(-1, OutputStart)]).is_empty());
    }

    #[test]
    fn prompt_jumps_pick_the_nearest_above_or_below_the_top() {
        let prompts = [-30, -12, -5, 3];
        assert_eq!(prompt_target(&prompts, 0, true), Some(-5));
        assert_eq!(prompt_target(&prompts, -5, true), Some(-12));
        assert_eq!(prompt_target(&prompts, -30, true), None);
        assert_eq!(prompt_target(&prompts, -30, false), Some(-12));
        assert_eq!(prompt_target(&prompts, -5, false), Some(3));
        assert_eq!(prompt_target(&prompts, 3, false), None);
        assert_eq!(prompt_target(&[], 0, true), None);
    }

    /// A zsh session with NyX's integration (OSC 133 C before a command,
    /// D before each prompt), scrolled through with ⌘↑ / ⌘↓.
    #[test]
    fn prompt_offsets_follow_shell_marks() {
        let mut out = String::new();
        for n in 0..3 {
            out.push_str(&format!("\x1b]133;D;0\x07$ cmd{n}\r\n\x1b]133;C\x07"));
            for k in 0..6 {
                out.push_str(&format!("out{n}.{k}\r\n"));
            }
        }
        out.push_str("\x1b]133;D;0\x07$ ");
        let mut t = term(20, 5, &out);
        // The prompts are on lines -17, -10 and -3 of the scrollback and 4 on screen.
        let prompts = prompt_lines(&t.semantic_marks());
        assert_eq!(prompts, vec![-17, -10, -3, 4]);
        let jump = |t: &mut Terminal, up: bool| {
            let off = prompt_offset(t, up)?;
            let cur = t.display_offset() as i32;
            t.scroll_display(Scroll::Delta(off as i32 - cur));
            Some(t.display_offset())
        };
        assert_eq!(jump(&mut t, true), Some(3));
        assert_eq!(jump(&mut t, true), Some(10));
        assert_eq!(jump(&mut t, true), Some(17));
        assert_eq!(jump(&mut t, true), None);
        assert_eq!(jump(&mut t, false), Some(10));
        assert_eq!(jump(&mut t, false), Some(3));
        assert_eq!(jump(&mut t, false), Some(0));
        // Without marks the keys do nothing.
        let t = term(20, 5, &"x\r\n".repeat(30));
        assert_eq!(prompt_offset(&t, true), None);
        assert_eq!(prompt_offset(&t, false), None);
    }

    #[test]
    fn select_all_covers_scrollback_and_screen_text() {
        let t = term(10, 4, "first\r\n\r\nmid\r\nx\r\ny\r\nlast\r\n");
        assert!(t.history_len() > 0);
        let (a, b) = select_all_range(&t).unwrap();
        assert_eq!(a, Point::new(-(t.history_len() as i32), 0));
        assert_eq!(t.row(a.line).unwrap().content_len(), 5);
        assert_eq!(b, Point::new(2, 9));
        let mut t = t;
        t.start_selection(nyx_vt::SelectionKind::Lines, a, nyx_vt::Side::Left);
        t.update_selection(b, nyx_vt::Side::Right);
        assert_eq!(t.selection_to_string().unwrap(), "first\n\nmid\nx\ny\nlast");
        // Nothing to select on an empty screen.
        assert_eq!(select_all_range(&term(10, 4, "")), None);
    }
}
