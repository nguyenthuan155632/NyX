//! Which lines are on screen: what the editor says of a frame.

use std::ops::Range;

use crate::editor::Editor;
use crate::text;

/// The form of what is told. NyX takes no other than its own.
const FORM: &str = "1";

/// Stands among the pins for the lines of a review that are marked (see
/// `crate::reviewed`), while they are: what is given out counts from 1.
pub const MARK: u64 = 0;

/// Rows and columns of the screen from the first cell to the one before
/// `end`, going on from row to row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cells {
    pub start: (usize, usize),
    pub end: (usize, usize),
}

/// A piece of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub chars: Range<usize>,
    /// The first line it has something of and the last, from 0.
    pub lines: (usize, usize),
    /// Where it is on screen; `None` when none of its rows is in view.
    pub cells: Option<Cells>,
}

/// What a frame shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// Names the editor: another one has another.
    pub key: String,
    /// Counts what this editor told: a later one says more.
    pub seq: u64,
    /// The state of the text. Each change makes another.
    pub rev: u64,
    /// Columns and rows of the screen it was drawn for.
    pub size: (usize, usize),
    /// Cells before the text, for the line numbers.
    pub gutter: usize,
    /// The file has unsaved changes.
    pub unsaved: bool,
    /// The first line in view, from 0, and how many of its rows are above.
    pub top: usize,
    pub above: usize,
    /// The rows in view of each line from `top` on: more than one where it
    /// wraps.
    pub rows: Vec<usize>,
    pub selection: Option<Part>,
    /// What was given out and is followed, by its number, after [`MARK`].
    pub pins: Vec<(u64, Part)>,
}

impl View {
    /// Where the marked lines of a review are.
    pub fn mark(&self) -> Option<&Part> {
        self.pins.iter().find(|(id, _)| *id == MARK).map(|(_, part)| part)
    }

    /// What `ed` shows now, as it was drawn.
    pub(crate) fn of(ed: &Editor, key: &str, seq: u64) -> View {
        let mut rows: Vec<usize> = Vec::new();
        let mut last = None;
        // Too small a window shows no text (see `view::compose`).
        let shows = ed.height >= 3 && ed.width > ed.gutter();
        let mut at = shows.then_some((ed.top, ed.top_row));
        for _ in 0..ed.text_rows() {
            let Some((line, row)) = at else {
                break;
            };
            match rows.last_mut() {
                Some(n) if last == Some(line) => *n += 1,
                _ => rows.push(1),
            }
            last = Some(line);
            at = ed.next_row((line, row));
        }
        let part = |chars: Range<usize>| Part::of(ed, chars, shows);
        View {
            key: key.into(),
            seq,
            rev: ed.version,
            size: (ed.width, ed.height),
            gutter: ed.gutter(),
            unsaved: ed.modified(),
            top: ed.top,
            above: ed.top_row,
            rows,
            selection: Some(ed.sel.range()).filter(|r| !r.is_empty()).map(part),
            pins: ed.marked_chars().map(|chars| (MARK, chars)).into_iter().chain(ed.pins.iter()).map(|(id, chars)| (id, part(chars))).collect(),
        }
    }

    /// The line that row `row` of the screen shows, counted with the title.
    pub fn line_at(&self, row: usize) -> Option<usize> {
        let mut left = row.checked_sub(1)?;
        self.rows.iter().position(|&n| {
            let here = left < n;
            left = left.saturating_sub(n);
            here
        })
        .map(|i| self.top + i)
    }

    /// The rows of the screen that show `line`.
    pub fn rows_of(&self, line: usize) -> Range<usize> {
        let Some(i) = line.checked_sub(self.top).filter(|&i| i < self.rows.len()) else {
            return 0..0;
        };
        let start = 1 + self.rows[..i].iter().sum::<usize>();
        start..start + self.rows[i]
    }

    pub fn encode(&self) -> String {
        let rows = self.rows.chunk_by(|a, b| a == b).map(|run| match run.len() {
            1 => run[0].to_string(),
            n => format!("{}*{n}", run[0]),
        });
        let head = format!(
            "{FORM} {} {} {} {}x{} {} {} {}+{}:{} {}",
            self.key,
            self.seq,
            self.rev,
            self.size.0,
            self.size.1,
            self.gutter,
            u8::from(self.unsaved),
            self.top,
            self.above,
            rows.collect::<Vec<_>>().join(","),
            self.selection.as_ref().map_or("-".into(), Part::encode),
        );
        self.pins.iter().fold(head, |told, (id, part)| format!("{told} {id}={}", part.encode()))
    }

    /// `None` for anything but what `encode` makes.
    pub fn parse(told: &str) -> Option<View> {
        let mut words = told.split(' ');
        if words.next()? != FORM {
            return None;
        }
        let key = words.next().filter(|k| !k.is_empty())?.to_string();
        let (seq, rev) = (words.next()?.parse().ok()?, words.next()?.parse().ok()?);
        let size: (usize, usize) = pair(words.next()?, 'x')?;
        let gutter = words.next()?.parse().ok()?;
        let unsaved = matches!(words.next()?, "1");
        let (top, runs) = words.next()?.split_once(':')?;
        let (top, above) = pair(top, '+')?;
        let mut rows = Vec::new();
        for run in runs.split(',').filter(|run| !run.is_empty()) {
            let (n, times): (usize, usize) = if run.contains('*') { pair(run, '*')? } else { (run.parse().ok()?, 1) };
            // No more than there are, whatever is told.
            if n == 0 || times.checked_add(rows.len())? > size.1 {
                return None;
            }
            rows.resize(rows.len() + times, n);
        }
        let selection = match words.next()? {
            "-" => None,
            part => Some(Part::parse(part)?),
        };
        let pin = |word: &str| {
            let (id, part) = word.split_once('=')?;
            Some((id.parse().ok()?, Part::parse(part)?))
        };
        let pins = words.map(pin).collect::<Option<_>>()?;
        Some(View { key, seq, rev, size, gutter, unsaved, top, above, rows, selection, pins })
    }
}

impl Part {
    /// `chars` of the text of `ed`. A part that ends where a line starts has
    /// nothing of that line.
    pub(crate) fn of(ed: &Editor, chars: Range<usize>, shows: bool) -> Part {
        let rope = ed.rope();
        let first = rope.char_to_line(chars.start);
        let last = rope.char_to_line(chars.end);
        let last = if last > first && rope.line_to_char(last) == chars.end { last - 1 } else { last };
        let cells = shows.then(|| cells(ed, chars.start, chars.end.min(text::line_end(rope, last)))).flatten();
        Part { chars, lines: (first, last), cells }
    }

    fn encode(&self) -> String {
        let cells = self.cells.map_or("-".into(), |c| format!("{}.{}-{}.{}", c.start.0, c.start.1, c.end.0, c.end.1));
        format!("{}-{}@{}-{}@{cells}", self.chars.start, self.chars.end, self.lines.0, self.lines.1)
    }

    fn parse(told: &str) -> Option<Part> {
        let mut words = told.split('@');
        let (start, end) = pair(words.next()?, '-')?;
        let lines = pair(words.next()?, '-')?;
        let cells = match words.next()? {
            "-" => None,
            cells => {
                let (start, end) = cells.split_once('-')?;
                Some(Cells { start: pair(start, '.')?, end: pair(end, '.')? })
            }
        };
        Some(Part { chars: start..end, lines, cells })
    }
}

/// Where the text from char `start` to `end` is on screen, what is out of
/// view cut off.
fn cells(ed: &Editor, start: usize, end: usize) -> Option<Cells> {
    let gutter = ed.gutter();
    let col = |col: usize| gutter + col.saturating_sub(ed.left).min(ed.text_cols());
    let row = |at: (usize, usize)| ed.screen_row(at).map(|y| y + 1);
    let top = (ed.top, ed.top_row);
    let (from, to) = (ed.visual(start), ed.visual(end));
    let first = match row((from.0, from.1)) {
        Some(y) => (y, col(from.2)),
        None if (from.0, from.1) < top => (1, gutter),
        None => return None,
    };
    let last = match row((to.0, to.1)) {
        Some(y) => (y, col(to.2)),
        None if (to.0, to.1) < top => return None,
        None => (ed.text_rows(), ed.width),
    };
    Some(Cells { start: first, end: last })
}

fn pair<A: std::str::FromStr, B: std::str::FromStr>(told: &str, by: char) -> Option<(A, B)> {
    let (a, b) = told.split_once(by)?;
    Some((a.parse().ok()?, b.parse().ok()?))
}
