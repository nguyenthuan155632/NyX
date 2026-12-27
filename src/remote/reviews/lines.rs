//! The lines that a finding is about: where they are now, or as they were
//! reviewed when they are not there any more.

use std::ops::Range;
use std::path::Path;

use nyx_git::Repo;
use nyx_remote::{DiffLine, FindingLines, Hunk, LineKind};
use nyx_review::limits::MAX_FILE;
use nyx_review::source::Checked;
use nyx_review::{Anchor, Location, Place, Resolution, Review, Side, anchor};

use super::primary;
use crate::remote::changes;

/// How many lines are shown on each side of them.
const AROUND: usize = 3;
const NO_PLACE: &str = "this finding names no lines";
const NO_LINES: &str = "these lines are not there any more";
const UNSEEN: &str = "the lines of this finding cannot be read";

/// The lines of item `at` of `review`. With `now`, what is in the place that the
/// reviewer named, whatever it says.
pub fn of(review: &Review, at: usize, checked: Option<&Checked>, now: bool) -> Result<FindingLines, String> {
    let item = &review.items[at];
    let (n, location) = primary(item).ok_or(NO_PLACE)?;
    if now {
        return in_place(review, location, checked).map(|hunk| FindingLines { hunk, stale: false });
    }
    let found = checked.and_then(|checked| Some((checked, checked.places.get(at)?.get(n)?)));
    match found {
        Some((checked, Resolution::Resolved(Place::Diff(place)))) => {
            let hunk = &checked.diff.files[place.file].hunks[place.hunk];
            Ok(FindingLines { hunk: around(hunk, place.lines.clone()), stale: false })
        }
        Some((_, Resolution::Resolved(Place::File))) => in_file(review, location).map(|hunk| FindingLines { hunk, stale: false }),
        _ => item.anchor(n).map(|anchor| FindingLines { hunk: reviewed(anchor, location), stale: true }).ok_or_else(|| UNSEEN.into()),
    }
}

/// `lines` of `hunk` with a few around them.
fn around(hunk: &nyx_git::Hunk, lines: Range<usize>) -> Hunk {
    let range = lines.start.saturating_sub(AROUND)..(lines.end + AROUND).min(hunk.lines.len());
    // Of what is before it only the lines of a side count for its numbers.
    let before = &hunk.lines[..range.start];
    let after = |start: u32, has: fn(&nyx_git::DiffLine) -> bool| start + before.iter().filter(|line| has(line)).count() as u32;
    Hunk {
        old_start: after(hunk.old_start, |line| line.old_line.is_some()),
        new_start: after(hunk.new_start, |line| line.new_line.is_some()),
        section: changes::section(&hunk.header),
        lines: hunk.lines[range].iter().map(changes::line).collect(),
    }
}

/// What was reviewed, as far as it was kept.
fn reviewed(anchor: &Anchor, location: &Location) -> Hunk {
    plain(location.side(), location.range().0, anchor.text.split('\n'))
}

/// Lines from `start` on, which are on `side` of a diff or in a file.
fn plain<'a>(side: Option<Side>, start: u32, lines: impl Iterator<Item = &'a str>) -> Hunk {
    let line = |(n, text): (u32, &str)| {
        let (old, new) = if side == Some(Side::Old) { (Some(n), None) } else { (None, Some(n)) };
        DiffLine { kind: LineKind::Context, old, new, text: text.into() }
    };
    Hunk { old_start: start, new_start: start, section: None, lines: (start..).zip(lines).map(line).collect() }
}

fn in_place(review: &Review, location: &Location, checked: Option<&Checked>) -> Result<Hunk, String> {
    if let (Some(side), Some(checked)) = (location.side(), checked) {
        if let Ok((place, _)) = anchor::find(&checked.diff, location.path(), side, location.range()) {
            return Ok(around(&checked.diff.files[place.file].hunks[place.hunk], place.lines));
        }
        // What was before a change is in no file.
        if side == Side::Old {
            return Err(NO_LINES.into());
        }
    }
    in_file(review, location)
}

/// The lines at `location` in the file as it is, with a few around them.
fn in_file(review: &Review, location: &Location) -> Result<Hunk, String> {
    let repo = Repo::open(&review.root).map_err(|why| why.to_string())?;
    let bytes = repo.working_file(Path::new(location.path()), MAX_FILE).map_err(|why| why.to_string())?.ok_or("the file is not there any more")?;
    let content = String::from_utf8_lossy(&bytes);
    let (start, end) = location.range();
    let first = (start as usize).saturating_sub(AROUND + 1);
    let lines: Vec<&str> = content.lines().skip(first).take(end as usize + AROUND - first).collect();
    if first + lines.len() < start as usize {
        return Err(NO_LINES.into());
    }
    Ok(plain(None, first as u32 + 1, lines.into_iter()))
}
