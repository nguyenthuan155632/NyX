//! What reads git for a review: the lines each location is tied to, and where
//! those lines are now. `nyx review` runs this where the agent works, and the
//! Git panel on a thread of its own; NyX's event loop never does. Every call
//! blocks.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use nyx_git::github::PrEnds;
use nyx_git::{Diff, Repo};

use crate::anchor::{self, Anchor, Binding, Missing, Place, Resolution, fingerprint};
use crate::finding::{Finding, Location, Side};
use crate::item::Item;
use crate::limits::{self, MAX_FILE, MAX_TITLE};
use crate::lines::Lines;
use crate::moved;
use crate::review::{Comparison, Snapshot};
use crate::sides::Sides;
pub use crate::sides::{What, begin, pull};

/// The top folder of `repo` with no link in it, as a review names it.
pub fn root(repo: &Repo) -> Result<String, String> {
    let root = repo.root().canonicalize().map_err(|e| format!("cannot read {}: {e}", repo.root().display()))?;
    root.into_os_string().into_string().map_err(|_| "the path of the repository is not UTF-8".into())
}

const NONE: &str = "there is no such file";
const OUTSIDE: &str = "it leads out of the repository";
/// Bytes that are no UTF-8 all look the same once they are read as text, so
/// whether they changed could not be told.
const NOT_TEXT: &str = "a line of it is not UTF-8 text";

/// The file `path` of the repository at `root`, which it does not leave, also
/// not through a link. A review leads to no other file.
pub fn inside(root: &Path, path: &str) -> Result<PathBuf, &'static str> {
    let full = root.join(path).canonicalize().map_err(|_| NONE)?;
    let root = root.canonicalize().map_err(|_| "there is no such repository")?;
    match full {
        full if !full.starts_with(&root) => Err(OUTSIDE),
        full if !full.is_file() => Err("it is not a file"),
        full => Ok(full),
    }
}

/// The locations of a finding, tied to the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    /// One for each location, in their order.
    pub bindings: Vec<Binding>,
    /// What the agent should know: locations that are not there, and a
    /// working tree that is not the one the review began with.
    pub warnings: Vec<String>,
}

/// Tie each location of `finding` to its lines in what is reviewed. One that
/// has no such lines is unavailable, and says why; it is never moved.
pub fn bind(repo: &Repo, comparison: &Comparison, at: &Snapshot, finding: &Finding) -> Result<Bound, String> {
    let mut warnings = Vec::new();
    let mut bindings = Vec::new();
    let mut diff = None;
    let sides = Sides::then(comparison, at)?;
    for location in &finding.locations {
        let found = match location {
            Location::Diff { path, side, .. } => {
                let diff = match &mut diff {
                    Some(diff) => diff,
                    none => {
                        let now = sides.diff(repo)?;
                        if at.fingerprint.as_ref().is_some_and(|then| *then != fingerprint(&now)) {
                            let what = if *comparison == Comparison::Staged { "what is staged" } else { "the working tree" };
                            warnings.push(format!("{what} has changed since the review began; the lines are taken as they are now"));
                        }
                        none.insert(now)
                    }
                };
                in_diff(diff, path, *side, location.range())
            }
            Location::File { path, .. } => in_file(repo, &sides, path, location.range()).map_err(|why| (why, String::new())),
        };
        bindings.push(match found {
            Ok(anchor) => Binding::Bound(anchor),
            Err((reason, more)) => {
                warnings.push(format!("{} is unavailable: {reason}{more}", location.label()));
                Binding::Unavailable { reason }
            }
        });
    }
    Ok(Bound { bindings, warnings })
}

/// The anchor of lines of the diff, or why there is none and what there is.
fn in_diff(diff: &Diff, path: &str, side: Side, range: (u32, u32)) -> Result<Anchor, (String, String)> {
    let (place, lines) = anchor::find(diff, path, side, range).map_err(|missing| {
        let more = if missing == Missing::Lines { shown(diff, path, side) } else { String::new() };
        (missing.to_string(), more)
    })?;
    if !anchor::is_text(&lines) {
        return Err((NOT_TEXT.into(), String::new()));
    }
    let name = |side| anchor::path_on(&diff.files[place.file], side).map(String::from);
    Ok(Anchor::new((name(Side::Old), name(Side::New)), &lines).between(anchor::beside(diff, &place)))
}

/// Which lines of `path` the diff shows on `side`: "; it shows 10-15, 41-43".
fn shown(diff: &Diff, path: &str, side: Side) -> String {
    let hunks = anchor::file_of(diff, path, side).map(|f| diff.files[f].hunks.as_slice()).unwrap_or_default();
    let ranges = hunks.iter().map(|h| if side == Side::Old { (h.old_start, h.old_count) } else { (h.new_start, h.new_count) });
    let ranges: Vec<String> = ranges.filter(|(_, n)| *n > 0).map(|(start, n)| format!("{start}-{}", start + n - 1)).collect();
    if ranges.is_empty() { String::new() } else { format!("; it shows {}", ranges.join(", ")) }
}

/// The anchor of lines of a file, as it is in what is reviewed.
fn in_file(repo: &Repo, sides: &Sides, path: &str, range: (u32, u32)) -> Result<Anchor, String> {
    let content = sides.file(repo, Side::New, path).map_err(|e| one_line(&e))?;
    // A link to a file elsewhere is no file of the repository.
    let content = content.ok_or_else(|| inside(repo.root(), path).err().filter(|why| *why == OUTSIDE).unwrap_or(NONE))?;
    if content.iter().take(8000).any(|&b| b == 0) {
        return Err("it is not a text file".into());
    }
    let content = Lines::new(String::from_utf8_lossy(&content).into_owned());
    let lines = content.range(range).ok_or_else(|| match content.count() {
        0 => "it is empty".to_string(),
        1 => "it has only 1 line".to_string(),
        n => format!("it has only {n} lines"),
    })?;
    if !anchor::is_text(&lines) {
        return Err(NOT_TEXT.into());
    }
    Ok(Anchor::new((None, None), &lines).between(content.beside(range)))
}

/// A reason as a binding takes it.
fn one_line(why: &str) -> String {
    let why: String = why.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    limits::cut(&why, MAX_TITLE).into()
}

/// Where the findings of a review are now.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub diff: Diff,
    /// For each finding, one for each of its locations.
    pub places: Vec<Vec<Resolution>>,
    /// What to ask the person about.
    pub offers: Vec<Offer>,
}

/// Lines that are not at their place any more, and are at one other place, and
/// only there: in the diff when it shows them, else in the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// An index in the findings asked about, and one in its locations.
    pub item: usize,
    pub location: usize,
    pub to: Location,
}

/// Read the diff of a review as it is now, and look for `items` in it. Those
/// of a file are looked for in the working tree. For a pull request `pull`
/// says which commits it compares by now; without it, it is as it was.
pub fn check(repo: &Repo, comparison: &Comparison, at: &Snapshot, pull: Option<&PrEnds>, items: &[Arc<Item>]) -> Result<Checked, String> {
    let sides = Sides::now(repo, comparison, at, pull)?;
    let diff = sides.diff(repo)?;
    let mut files = Files { repo, sides: &sides, diff: &diff, read: Vec::new() };
    let mut offers = Vec::new();
    let mut places = Vec::with_capacity(items.len());
    for (n, item) in items.iter().enumerate() {
        let mut found = Vec::with_capacity(item.bindings.len());
        for (i, binding) in item.bindings.iter().enumerate() {
            let (Some(location), Binding::Bound(anchor)) = (item.location(i), binding) else {
                let reason = if let Binding::Unavailable { reason } = binding { reason.as_str() } else { NONE };
                found.push(Resolution::Unavailable(reason.into()));
                continue;
            };
            let moved = item.moved.iter().any(|m| m.location == i);
            let place = files.place(anchor, location, moved);
            if place == Resolution::Stale
                && let Some(to) = files.offer(anchor, location, moved)
            {
                offers.push(Offer { item: n, location: i, to });
            }
            found.push(place);
        }
        places.push(found);
    }
    Ok(Checked { diff, places, offers })
}

/// What one check looks in: the diff, and the files read for it, as many
/// findings can be of a few.
struct Files<'a> {
    repo: &'a Repo,
    sides: &'a Sides,
    diff: &'a Diff,
    read: Vec<ReadFile>,
}

struct ReadFile {
    /// `None` for the working tree.
    side: Option<Side>,
    path: String,
    /// `None` when there is no such file.
    lines: Option<Lines>,
}

impl Files<'_> {
    /// `path` in the working tree.
    fn now(&mut self, path: &str) -> Option<&Lines> {
        self.get(None, path)
    }

    fn get(&mut self, side: Option<Side>, path: &str) -> Option<&Lines> {
        let at = self.read.iter().position(|f| f.side == side && f.path == path).unwrap_or_else(|| {
            let content = match side {
                Some(side) => self.sides.file(self.repo, side, path).ok().flatten(),
                None => self.repo.working_file(Path::new(path), MAX_FILE).ok().flatten(),
            };
            self.read.push(ReadFile { side, path: path.into(), lines: content.map(|c| Lines::new(String::from_utf8_lossy(&c).into_owned())) });
            self.read.len() - 1
        });
        self.read[at].lines.as_ref()
    }

    /// The name of the file of `location` in the diff: the one by which it was
    /// reviewed, or, once the person gave it another place, the one of that.
    fn name<'l>(&self, anchor: &'l Anchor, location: &'l Location, moved: bool) -> &'l str {
        if moved { location.path() } else { anchor.name(location, self.diff) }
    }

    /// Where `location` is now.
    fn place(&mut self, anchor: &Anchor, location: &Location, moved: bool) -> Resolution {
        let (place, side, path, beside) = match location.side() {
            Some(side) => {
                let place = anchor.in_diff(self.name(anchor, location, moved), location, self.diff);
                let Resolution::Resolved(Place::Diff(at)) = &place else { return place };
                let path = anchor::path_on(&self.diff.files[at.file], side).unwrap_or(location.path()).to_string();
                let beside = anchor::beside(self.diff, at);
                (place, Some(side), path, beside)
            }
            None => {
                let path = location.path();
                if inside(self.repo.root(), path) == Err(OUTSIDE) {
                    return Resolution::Unavailable(OUTSIDE.into());
                }
                let lines = self.now(path);
                let place = anchor.in_file(location, lines);
                // On another branch the files are those of that one.
                if place == Resolution::Stale
                    && let Some(branch) = &self.sides.away
                {
                    return Resolution::Unavailable(format!("{} is not checked out", limits::cut(branch, MAX_TITLE / 2)));
                }
                (place, None, path.to_string(), self.now(path).map_or((None, None), |l| l.beside(location.range())))
            }
        };
        // Its lines are there, but beside them is something else. When the
        // same text is elsewhere too, this can be that, which moved here.
        if place != Resolution::Stale && anchor.moved_from(beside) {
            let (start, end) = location.range();
            let only = self.get(side, &path).and_then(|lines| moved::only(anchor, end - start + 1, lines));
            if only != Some((start, end)) {
                return Resolution::Stale;
            }
        }
        place
    }

    /// The one other place of the lines of `location`, which are not there any
    /// more. They have to be in the file once, not only in what the diff shows
    /// of it.
    fn offer(&mut self, anchor: &Anchor, location: &Location, moved: bool) -> Option<Location> {
        let (start, end) = location.range();
        let count = end - start + 1;
        let mut path = location.path();
        if let Some(side) = location.side() {
            let named = anchor::file_of(self.diff, self.name(anchor, location, moved), side).and_then(|f| anchor::path_on(&self.diff.files[f], side));
            path = named.or(anchor.path_on(side)).unwrap_or(path);
            let (start, end) = moved::only(anchor, count, self.get(Some(side), path)?)?;
            let to = Location::Diff { path: path.into(), side, start, end };
            if matches!(anchor.in_diff(path, &to, self.diff), Resolution::Resolved(_)) {
                return Some(to);
            }
            if side == Side::Old || self.sides.away.is_some() {
                return None;
            }
        }
        let (start, end) = moved::only(anchor, count, self.now(path)?)?;
        Some(Location::File { path: path.into(), start, end })
    }
}

#[cfg(test)]
pub(crate) mod tests;
