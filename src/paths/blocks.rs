use std::path::PathBuf;
use std::time::Instant;

/// Most command blocks remembered per pane.
pub(super) const MAX_BLOCKS: usize = 256;

/// Rows looked through for the shell's mark above a row.
const MAX_SCAN: u64 = 10_000;

/// Where each command of a pane ran: the directory relative paths in its
/// output are in, by the absolute row its output starts on (OSC 133;C).
#[derive(Default)]
pub struct Blocks {
    pub(super) list: std::collections::VecDeque<Block>,
    /// The terminal's width the rows were counted at: a reflow moves them.
    cols: usize,
    /// While a program on another machine runs: its block, and the blocks a
    /// shell over there opened inside it, not ended yet. 0 otherwise.
    remote_depth: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Block {
    pub(super) start: u64,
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
