//! Pointing at the lines of a diff in the Git panel. What they are called is
//! what the diff says of them, their numbers and their side, never where
//! they are on the screen; and with them goes a little of the hunk they are
//! in, as git wrote it. A pick only reads what the panel holds (see
//! `gitpanel::pointing`): nothing is staged, opened or selected by it.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use nyx_git::{Diff, DiffLine, FileDiff, Hunk, LineKind};

use super::editor::called;
use super::payload;
use super::target::{Excerpt, Look, Source, Target};
use super::{Keys, Picked, Pilot};
use crate::gitpanel::pointing::{At, Of, Shown, Side};
use crate::scene::Rect;

/// Why nothing is picked where there is something to see.
pub const CHANGED: &str = "This file changed just now: point at it again once its diff is read";
pub const BUTTONS: &str = "While Pilot points, the buttons of a diff do nothing: close Pilot to use them";

/// Lines of the hunk that are shared around those that were picked.
const AROUND: usize = 3;
/// Most lines of the hunk a selection takes, and most of their characters:
/// the rest of what is shared of a target is for those around them.
const MOST: usize = 40;
const LONG: usize = 5_000;

/// Lines of a diff that were picked. They are the same while a diff of the
/// same has them all: with their numbers, their signs and their text.
#[derive(Clone, PartialEq)]
pub struct Anchor {
    root: PathBuf,
    of: Of,
    /// The file, as it was and as it is now.
    old: Option<PathBuf>,
    new: Option<PathBuf>,
    lines: Vec<Line>,
    /// It was seen to be gone, and does not come back.
    gone: bool,
}

/// How many lines and no more: neither they nor the file are in a log.
impl std::fmt::Debug for Anchor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Anchor({} lines)", self.lines.len())
    }
}

#[derive(Clone, PartialEq)]
struct Line {
    side: Side,
    number: u32,
    kind: LineKind,
    text: String,
}

/// What is under the pointer.
pub struct Found {
    shown: Rc<Shown>,
    pub anchor: Anchor,
    /// The lines, all of one hunk and in its order.
    at: Vec<At>,
}

/// What would be picked at `pos`: the lines of the range that is chosen when
/// it is in that, else the line there. `None` where there is no line: on a
/// header, on what is between the lines and on the blank half of a row.
pub fn find(shown: &Rc<Shown>, pos: (f32, f32)) -> Option<Found> {
    let here = shown.line_at(pos)?;
    let file = shown.diff.files.get(here.file)?;
    let hunk = file.hunks.get(here.hunk)?;
    let same = |at: &&At| (at.file, at.hunk, at.line) == (here.file, here.hunk, here.line);
    let at = match shown.range.iter().find(same) {
        Some(chosen) => {
            let mut all: Vec<At> = shown.range.iter().filter(|at| (at.file, at.hunk) == (here.file, here.hunk)).copied().collect();
            all.sort_by_key(|at| at.line);
            near(hunk, all, chosen.line)
        }
        None => vec![here],
    };
    let lines = at.iter().map(|at| Line::of(hunk.lines.get(at.line)?, at.side)).collect::<Option<Vec<_>>>()?;
    let anchor = Anchor { root: shown.root.clone(), of: shown.of.clone(), old: file.old_path.clone(), new: file.new_path.clone(), lines, gone: false };
    Some(Found { shown: Rc::clone(shown), anchor, at })
}

/// Of the lines `all` of a range those around `line` that can be shared
/// whole, with what is between them.
fn near(hunk: &Hunk, all: Vec<At>, line: usize) -> Vec<At> {
    let Some(at) = all.iter().position(|a| a.line == line) else {
        return all;
    };
    let fits = |from: usize, to: usize| {
        let lines = &hunk.lines[all[from].line..=all[to].line];
        lines.len() <= MOST && lines.iter().map(length).sum::<usize>() <= LONG
    };
    let (mut from, mut to) = (at, at);
    loop {
        let up = from > 0 && fits(from - 1, to);
        from -= usize::from(up);
        let down = to + 1 < all.len() && fits(from, to + 1);
        to += usize::from(down);
        if !up && !down {
            return all[from..=to].to_vec();
        }
    }
}

/// A press on the diff that `shown` tells of, at `pos`.
pub fn pick(pilot: &mut Pilot, found: Found) -> Picked {
    pilot.set_keys(Keys::Held);
    if let Some(slot) = pilot.already(|t| found.is(t)) {
        return Picked::Already(slot);
    }
    if pilot.turns.targets().any(|t| found.is(t)) {
        return Picked::Waits(None);
    }
    pilot.pin(found.target())
}

impl Found {
    /// Whether `target` is just that.
    pub fn is(&self, target: &Target) -> bool {
        matches!(&target.source, Source::Diff(anchor) if anchor.is_same(&self.anchor))
    }

    pub fn rows(&self) -> Vec<(Rect, Rect)> {
        rows(&self.shown, &self.at)
    }

    fn target(self) -> Target {
        let hunk = &self.shown.diff.files[self.at[0].file].hunks[self.at[0].hunk];
        let excerpt = excerpt(hunk, self.at[0].line, self.at[self.at.len() - 1].line);
        Target { label: self.anchor.label(), excerpt, source: Source::Diff(self.anchor), line: false, alone: None, picked: None }
    }
}

impl Line {
    /// A line of a diff that has no number on its side, as a removed one of a
    /// conflict, is none that can be told from others.
    fn of(line: &DiffLine, side: Side) -> Option<Line> {
        Some(Line { side, number: number(line, side)?, kind: line.kind, text: line.text.clone() })
    }

    fn is(&self, line: &DiffLine) -> bool {
        number(line, self.side) == Some(self.number) && line.kind == self.kind && line.text == self.text
    }
}

fn number(line: &DiffLine, side: Side) -> Option<u32> {
    match side {
        Side::Old => line.old_line,
        Side::New => line.new_line,
    }
}

impl Anchor {
    /// Whether both are of the same lines.
    pub fn is_same(&self, other: &Anchor) -> bool {
        !self.gone && !other.gone && self.lines == other.lines && self.root == other.root && self.of.is_same(&other.of) && (&self.old, &self.new) == (&other.old, &other.new)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn of(&self) -> &Of {
        &self.of
    }

    /// The file, by the name the status has for it.
    pub fn path(&self) -> &Path {
        self.new.as_deref().or(self.old.as_deref()).unwrap_or(Path::new(""))
    }

    /// Where its lines are in `diff`; `None` when one of them is not.
    fn find(&self, diff: &Diff) -> Option<Vec<At>> {
        let is = |f: &FileDiff| f.old_path == self.old && f.new_path == self.new;
        let (file, found) = diff.files.iter().enumerate().find(|(_, f)| is(f))?;
        let at = |line: &Line| {
            found.hunks.iter().enumerate().find_map(|(hunk, h)| {
                let i = h.lines.iter().position(|l| line.is(l))?;
                Some(At { file, hunk, line: i, side: line.side })
            })
        };
        self.lines.iter().map(at).collect()
    }

    /// `src/login.rs · old 41-42, new 41-43 · unstaged`. Of a file with
    /// another name both are told.
    fn label(&self) -> String {
        let name = |path: &Option<PathBuf>| path.as_deref().map(|p| called(p, None, None));
        let file = match (name(&self.old), name(&self.new)) {
            (Some(old), Some(new)) if old != new => format!("{old} → {new}"),
            (old, new) => new.or(old).unwrap_or_default(),
        };
        let on = |side: Side, word: &str| {
            let numbers: Vec<u32> = self.lines.iter().filter(|l| l.side == side).map(|l| l.number).collect();
            (!numbers.is_empty()).then(|| format!("{word} {}", ranges(&numbers)))
        };
        let lines: Vec<String> = [on(Side::Old, "old"), on(Side::New, "new")].into_iter().flatten().collect();
        let of = match &self.of {
            Of::Unstaged => "unstaged".into(),
            Of::Staged => "staged".into(),
            Of::Untracked => "untracked".into(),
            Of::Commit { short, merge: false, .. } => format!("commit {short}"),
            Of::Commit { short, merge: true, .. } => format!("merge {short} against its first parent"),
            Of::Pull(number) => format!("PR #{number}"),
        };
        format!("{}{file} · {} · {of}", if self.gone { "was " } else { "" }, lines.join(", "))
    }
}

/// `41-43, 50`.
fn ranges(numbers: &[u32]) -> String {
    let runs = numbers.chunk_by(|a, b| a.checked_add(1) == Some(*b));
    let run = |run: &[u32]| match run {
        [first, .., last] => format!("{first}-{last}"),
        _ => run[0].to_string(),
    };
    runs.map(run).collect::<Vec<_>>().join(", ")
}

/// The rows of the lines `at` that are in view: their text, and the room
/// they have.
fn rows(shown: &Shown, at: &[At]) -> Vec<(Rect, Rect)> {
    at.iter().flat_map(|at| shown.pieces_of(*at)).map(|p| (p.text, p.row)).collect()
}

/// Where the lines of `anchor` are, with the diff `shown` in the panel. While
/// that is of something else they are out of view.
pub fn look(shown: Option<&Shown>, anchor: &Anchor) -> Look<Vec<(Rect, Rect)>> {
    if anchor.gone {
        return Look::Gone;
    }
    let same = |s: &&Shown| s.root == anchor.root && s.of.is_same(&anchor.of) && s.only.as_deref().is_none_or(|only| only == anchor.path());
    let Some(shown) = shown.filter(same) else {
        return Look::Away;
    };
    match anchor.find(&shown.diff).map(|at| rows(shown, &at)) {
        None => Look::Gone,
        Some(rows) if rows.is_empty() => Look::Away,
        Some(rows) => Look::Shown(rows),
    }
}

/// They are gone, for good. Whether that is news.
pub fn lose(target: &mut Target) -> bool {
    let Source::Diff(anchor) = &mut target.source else {
        return false;
    };
    anchor.gone = true;
    let label = anchor.label();
    target.rename(label)
}

/// `line` as git writes it, and what it says of its end.
fn written(line: &DiffLine) -> String {
    let sign = match line.kind {
        LineKind::Context => ' ',
        LineKind::Added => '+',
        LineKind::Removed => '-',
    };
    let end = if line.no_newline { "\n\\ No newline at end of file" } else { "" };
    format!("{sign}{}{end}", one_line(&line.text))
}

/// Characters it takes of what is shared, with its line break.
fn length(line: &DiffLine) -> usize {
    written(line).chars().count() + 1
}

/// A line of a diff stays one, whatever is in it.
fn one_line(text: &str) -> String {
    payload::clean(text.trim_end_matches('\r')).replace('\n', " ")
}

/// What is shared of `hunk` for its lines `first` to `last`: its header,
/// those lines, and a few around them while there is room.
fn excerpt(hunk: &Hunk, first: usize, last: usize) -> Excerpt {
    let header = one_line(&hunk.header);
    let rows = |line: &DiffLine| 1 + usize::from(line.no_newline);
    let taken = &hunk.lines[first..=last];
    // A line may be needed to say which is the first.
    let mut chars = (header.chars().count() + 80) + taken.iter().map(length).sum::<usize>();
    let mut lines = 2 + taken.iter().map(rows).sum::<usize>();
    let mut fits = |line: &DiffLine| {
        let all = (chars + length(line), lines + rows(line));
        let fits = all.0 <= payload::TEXT && all.1 <= payload::LINES;
        if fits {
            (chars, lines) = all;
        }
        fits
    };
    let (mut from, mut to) = (first, last);
    for _ in 0..AROUND {
        from -= usize::from(from > 0 && fits(&hunk.lines[from - 1]));
        to += usize::from(to + 1 < hunk.lines.len() && fits(&hunk.lines[to + 1]));
    }
    let mut text = vec![header];
    if from > 0 {
        text.push(format!("[lines left out: the next one is {}]", numbers(&hunk.lines[from])));
    }
    text.extend(hunk.lines[from..=to].iter().map(written));
    let mut excerpt = Excerpt::new(&text.join("\n"), from > 0 || to + 1 < hunk.lines.len());
    // Each line was made one before.
    let said = hunk.lines[from..=to].iter().map(|line| line.text.trim_end_matches('\r'));
    excerpt.unseen += said.chain([hunk.header.as_str()]).map(|line| payload::cleaned(line).1).sum::<usize>();
    excerpt
}

/// `old 88, new 90`: the header tells them only of the first line.
fn numbers(line: &DiffLine) -> String {
    let side = |word: &str, n: Option<u32>| n.map(|n| format!("{word} {n}"));
    [side("old", line.old_line), side("new", line.new_line)].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests;
