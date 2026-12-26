//! Pointing at the lines of NyX's own editor. It says with each frame which
//! line a row shows, and gives out the text of one when asked (see
//! `nyx_edit::pointing`): what is on the screen is never taken for the text,
//! as a line can be wrapped, scrolled sideways or changed since.

use std::path::Path;
use std::time::{Duration, Instant};

use nyx_edit::pointing::{Cells, Door, Most, Part, Take, Taken, View, What};
use nyx_vt::{Point, Terminal};

use super::asked;
use super::{payload, unseen};
use super::target::{self, Excerpt, Source, Target};
use super::terminal::{Span, on_row};
use super::{Picked, Pilot};

/// Why nothing can be picked in the editor of a pane, or was not.
pub const SILENT: &str = "This editor does not say which lines it shows: close the file and open it again to point at it";
pub const MOVED: &str = "The text changed just now: point at it again";
pub const MUTE: &str = "The editor did not answer: point at it again";

/// How long the editor may take to be told that a target is let go of.
const TOLD: Duration = Duration::from_millis(20);

/// Lines of an editor that were picked. The editor follows them, and says
/// where they are, until one of them is changed.
#[derive(Clone, PartialEq)]
pub struct Anchor {
    pub pane: u64,
    /// The editor, as it names itself, and its process.
    key: String,
    pub runs: Process,
    /// The number it follows them under, which is first in what it tells as
    /// number `since`.
    pin: u64,
    since: u64,
    /// The text it was picked in, and where in that.
    at: (u64, std::ops::Range<usize>),
    /// A line, not a selection.
    line: bool,
    /// The file, as the label calls it.
    file: String,
    /// The first line and the last, from 0, as last said.
    lines: (usize, usize),
    unsaved: bool,
    /// It was seen to be gone, and does not come back.
    gone: bool,
}

/// Not of which file: that is in no log.
impl std::fmt::Debug for Anchor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Anchor(pane {}, lines {:?})", self.pane, self.lines)
    }
}

/// A process, for telling it from a later one with its number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Process {
    pid: i32,
    started: (u64, u64),
}

impl Process {
    pub fn of(pid: i32) -> Option<Process> {
        Some(Process { pid, started: nyx_pty::process_started(pid)? })
    }

    #[cfg(test)]
    pub fn pid(self) -> i32 {
        self.pid
    }

    pub fn lives(self) -> bool {
        !nyx_pty::is_zombie(self.pid) && Process::of(self.pid) == Some(self)
    }
}

/// What is under the pointer.
#[derive(Debug)]
pub struct Found {
    view: View,
    what: What,
    /// The first line and the last; of a selection those it is on.
    lines: (usize, usize),
    pub spans: Vec<Span>,
}

/// What is asked of the editor for a pick.
#[derive(Debug, PartialEq)]
pub struct Question {
    pub pane: u64,
    pub key: String,
    pub take: Take,
}

/// What the editor that `door` is of says of the screen of `term`; else what
/// a click there does.
fn view(term: &Terminal, door: Option<&Door>) -> Result<View, Picked> {
    let view = term.editor_view().and_then(View::parse).filter(|view| door.is_some_and(|d| d.key == view.key));
    let view = view.ok_or(Picked::Cannot(SILENT))?;
    // It is about to draw for another size.
    if view.size == (term.cols(), term.lines()) { Ok(view) } else { Err(Picked::Nothing) }
}

/// What would be picked at `at`: the selection when it is in one, else the
/// line its row shows, all of it. `None` where there is no text.
pub fn find(term: &Terminal, door: Option<&Door>, at: Point) -> Option<Found> {
    found(term, view(term, door).ok()?, at)
}

fn found(term: &Terminal, view: View, at: Point) -> Option<Found> {
    let cell = (usize::try_from(at.line).ok()?, at.col);
    let line = view.line_at(cell.0)?;
    let inside = |part: &&Part| part.cells.is_some_and(|c| c.start <= cell && cell < c.end) && cell.1 >= view.gutter;
    if let Some(part) = view.selection.as_ref().filter(inside) {
        let spans = spans(term, &view, part.cells);
        if !spans.is_empty() {
            let what = What::Chars { chars: part.chars.clone(), near: line };
            return Some(Found { lines: part.lines, what, spans, view });
        }
    }
    let rows = view.rows_of(line);
    let cells = Cells { start: (rows.start, view.gutter), end: (rows.end.checked_sub(1)?, term.cols()) };
    let spans = spans(term, &view, Some(cells));
    (!spans.is_empty()).then_some(Found { lines: (line, line), what: What::Line(line), spans, view })
}

/// The cells of `cells` with text on them, row by row: not the numbers of
/// the lines, which are before it.
fn spans(term: &Terminal, view: &View, cells: Option<Cells>) -> Vec<Span> {
    let Some(Cells { start, end }) = cells else {
        return Vec::new();
    };
    let on = |row: usize| {
        let from = if row == start.0 { start.1.max(view.gutter) } else { view.gutter };
        let to = if row == end.0 { end.1 } else { term.cols() };
        on_row(term, row as i32, |col| (from..to).contains(&col)).map(|(from, to)| Span { row, from, to })
    };
    (start.0..=end.0).filter_map(on).collect()
}

/// Whether `target` is what was found in pane `pane`.
pub fn is_on(term: &Terminal, pane: u64, target: &Target, found: &Found) -> bool {
    let Source::Editor(anchor) = &target.source else {
        return false;
    };
    let same = |part: &Part| match found.what {
        What::Line(_) if anchor.line => part.lines == found.lines,
        _ => spans(term, &found.view, part.cells) == found.spans,
    };
    anchor.pane == pane && anchor.part(&found.view).is_some_and(same)
}

/// A press on the editor in pane `pane`, which `door` is of, at `at`.
pub fn pick(pilot: &mut Pilot, pane: u64, term: &Terminal, door: Option<&Door>, at: Point) -> Picked {
    let view = match view(term, door) {
        Ok(view) => view,
        Err(picked) => return picked,
    };
    let Some(found) = found(term, view, at) else {
        return Picked::Nothing;
    };
    if let Some(slot) = pilot.already(|t| is_on(term, pane, t, &found)) {
        return Picked::Already(slot);
    }
    let most = Most { lines: payload::LINES, chars: payload::TEXT };
    let take = Take { rev: found.view.rev, what: found.what, most };
    pilot.ask(asked::Question::Editor(Question { pane, key: found.view.key, take }))
}

impl Question {
    /// What the editor gave out for it, as a target. `runs` is its process,
    /// and `file` what the label calls the file.
    pub fn target(self, taken: Taken, runs: Process, file: String) -> Target {
        let anchor = Anchor {
            pane: self.pane,
            key: self.key,
            runs,
            pin: taken.pin,
            since: taken.seq,
            at: (taken.rev, taken.chars),
            line: matches!(self.take.what, What::Line(_)),
            file,
            lines: taken.lines,
            unsaved: taken.unsaved,
            gone: false,
        };
        Target { label: anchor.label(), excerpt: Excerpt::new(&taken.text, taken.cut), source: Source::Editor(anchor), line: false, alone: None, picked: None }
    }
}

impl Anchor {
    /// Where `view` says it is. Of another editor it says nothing.
    fn part<'v>(&self, view: &'v View) -> Option<&'v Part> {
        view.pins.iter().find(|(id, _)| *id == self.pin && view.key == self.key).map(|(_, part)| part)
    }

    /// Whether both are of the same text, picked twice.
    pub fn is_same(&self, other: &Anchor) -> bool {
        (self.pane, &self.key, &self.at) == (other.pane, &other.key, &other.at)
    }

    /// `src/login.rs:41-43 · unsaved`. Once it is gone the numbers may be of
    /// other lines: they are what they were.
    fn label(&self) -> String {
        let (first, last) = (self.lines.0 + 1, self.lines.1 + 1);
        let lines = if first == last { first.to_string() } else { format!("{first}-{last}") };
        let (was, unsaved) = (if self.gone { "was " } else { "" }, if self.unsaved { " · unsaved" } else { "" });
        format!("{was}{}:{lines}{unsaved}", self.file)
    }
}

/// Where the lines of `anchor` are at `now`, as the editor that has them says.
pub fn look(term: &Terminal, anchor: &Anchor, now: Instant) -> target::Look<Vec<Span>> {
    use target::Look;
    if anchor.gone {
        return Look::Gone;
    }
    seen(term, &anchor.key, now, |view| match anchor.part(view) {
        _ if view.seq < anchor.since => Look::Changing,
        Some(part) => Look::Shown(part.cells),
        None => Look::Gone,
    })
}

/// Where the lines of a review are at `now` that the editor `key` has marked:
/// it says so for as long as they are as they were reviewed, saved or not.
pub fn marked(term: &Terminal, key: &str, now: Instant) -> target::Look<Vec<Span>> {
    use target::Look;
    seen(term, key, now, |view| view.mark().map_or(Look::Gone, |part| Look::Shown(part.cells)))
}

/// Where the cells are that `of` finds in what the editor `key` says it shows.
fn seen(term: &Terminal, key: &str, now: Instant, of: impl FnOnce(&View) -> target::Look<Option<Cells>>) -> target::Look<Vec<Span>> {
    use target::Look;
    if term.sync_deadline().is_some_and(|at| at > now) {
        return Look::Changing;
    }
    // It left, or another one is there.
    let Some(view) = term.editor_view().and_then(View::parse).filter(|view| view.key == key) else {
        return Look::Gone;
    };
    let cells = match of(&view) {
        Look::Shown(cells) => cells,
        Look::Away => return Look::Away,
        Look::Changing => return Look::Changing,
        Look::Gone => return Look::Gone,
    };
    // Until it has drawn for the size the screen has now, nothing is where
    // it says.
    if view.size != (term.cols(), term.lines()) {
        return Look::Away;
    }
    match spans(term, &view, cells) {
        spans if spans.is_empty() => Look::Away,
        spans => Look::Shown(spans),
    }
}

/// The label says where the lines are now, and whether the file is saved.
/// Whether that is news.
pub fn follow(term: &Terminal, target: &mut Target) -> bool {
    let Source::Editor(anchor) = &mut target.source else {
        return false;
    };
    let Some(view) = term.editor_view().and_then(View::parse) else {
        return false;
    };
    let Some(part) = anchor.part(&view) else {
        return false;
    };
    (anchor.lines, anchor.unsaved) = (part.lines, view.unsaved);
    let label = anchor.label();
    target.rename(label)
}

/// They are gone, for good. Whether that is news.
pub fn lose(target: &mut Target) -> bool {
    let Source::Editor(anchor) = &mut target.source else {
        return false;
    };
    anchor.gone = true;
    let label = anchor.label();
    target.rename(label)
}

/// Lets go of the lines of `anchor`: the editor follows them no more.
pub fn forget(door: &Door, anchor: &Anchor) {
    if door.key == anchor.key {
        // One that has left follows nothing.
        let _ = door.drop_pin(anchor.pin, TOLD);
    }
}

/// What the label calls `file`: its path in the repository at `root` when it
/// is in there, else from the home directory, or all of it.
pub fn called(file: &Path, root: Option<&Path>, home: Option<&Path>) -> String {
    let within = |dir: Option<&Path>| file.strip_prefix(dir?).ok().filter(|rest| !rest.as_os_str().is_empty());
    let name = match (within(root), within(home)) {
        (Some(rest), _) => rest.display().to_string(),
        (None, Some(rest)) => format!("~/{}", rest.display()),
        (None, None) => file.display().to_string(),
    };
    // What cannot be seen is shown to be there: it is another name without.
    let mut shown = String::with_capacity(name.len());
    unseen::each(&name, |c, stays| shown.push(if stays && !c.is_control() { c } else { '\u{FFFD}' }));
    shown
}
