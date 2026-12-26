//! What reads git for a review: what is compared when it begins, the lines
//! each location is tied to, and where those lines are now. `nyx review` runs
//! this where the agent works, and the Git panel on a thread of its own; NyX's
//! event loop never does. Every call blocks.

use std::path::Path;
use std::sync::Arc;

use nyx_git::{Diff, DiffLimits, Repo};

use crate::anchor::{self, Anchor, Binding, Missing, Resolution, fingerprint};
use crate::finding::{Finding, Location, Side};
use crate::limits::MAX_FILE;
use crate::review::{Comparison, Item, Snapshot};

/// The top folder of `repo` with no link in it, as a review names it.
pub fn root(repo: &Repo) -> Result<String, String> {
    let root = repo.root().canonicalize().map_err(|e| format!("cannot read {}: {e}", repo.root().display()))?;
    root.into_os_string().into_string().map_err(|_| "the path of the repository is not UTF-8".into())
}

/// What to compare, and how it is right now: the branch with where it left
/// `base`, or without one the working tree with HEAD.
pub fn begin(repo: &Repo, base: Option<&str>) -> Result<(Comparison, Snapshot), String> {
    let head = repo.head_commit().map_err(text)?;
    let branch = repo.head_branch().map_err(text)?;
    let Some(name) = base else {
        let diff = repo.working_diff(DiffLimits::default()).map_err(text)?;
        return Ok((Comparison::Working, Snapshot { branch, head, fingerprint: Some(fingerprint(&diff)), ..Snapshot::default() }));
    };
    let head = head.ok_or("there is no commit yet, so there is nothing to compare with a base")?;
    let base = repo.resolve(name).map_err(|e| format!("there is no revision {name:?} to compare with: {e}"))?;
    let merge_base = repo.merge_base(&base, &head).map_err(text)?.ok_or_else(|| format!("HEAD and {name} have no commit in common"))?;
    let snapshot = Snapshot { branch, head: Some(head), base: Some(base), merge_base: Some(merge_base), fingerprint: None };
    Ok((Comparison::Branch { base: name.into() }, snapshot))
}

/// The diff as it was when the review began. A working tree has no past, so
/// for that it is the diff of now.
fn diff_then(repo: &Repo, comparison: &Comparison, at: &Snapshot) -> Result<Diff, String> {
    match (comparison, &at.merge_base, &at.head) {
        (Comparison::Working, ..) => repo.working_diff(DiffLimits::default()).map_err(text),
        (Comparison::Branch { .. }, Some(from), Some(to)) => repo.range_diff(from, to, DiffLimits::default()).map_err(text),
        _ => Err(not_yet(comparison, at)),
    }
}

/// The diff as it is now. When the base's name is gone, it starts where it
/// did when the review began.
fn diff_now(repo: &Repo, comparison: &Comparison, at: &Snapshot) -> Result<Diff, String> {
    let Comparison::Branch { base } = comparison else { return diff_then(repo, comparison, at) };
    let head = repo.head_commit().map_err(text)?.ok_or("there is no commit yet")?;
    let from = repo.resolve(base).ok().and_then(|base| repo.merge_base(&base, &head).ok().flatten()).or_else(|| at.merge_base.clone());
    let from = from.ok_or_else(|| format!("there is no {base} any more"))?;
    repo.range_diff(&from, &head, DiffLimits::default()).map_err(text)
}

fn not_yet(comparison: &Comparison, at: &Snapshot) -> String {
    format!("NyX cannot read a review of {} yet", comparison.label(at))
}

fn text(e: nyx_git::Error) -> String {
    e.to_string()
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
    for location in &finding.locations {
        let found = match location {
            Location::Diff { path, side, .. } => {
                let diff = match &mut diff {
                    Some(diff) => diff,
                    none => {
                        let now = diff_then(repo, comparison, at)?;
                        if at.fingerprint.as_ref().is_some_and(|then| *then != fingerprint(&now)) {
                            warnings.push("the working tree has changed since the review began; the lines are taken as they are now".into());
                        }
                        none.insert(now)
                    }
                };
                in_diff(diff, path, *side, location.range())
            }
            Location::File { path, .. } => in_file(repo, comparison, at, path, location.range()).map_err(|why| (why, String::new())),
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
    let file = &diff.files[place.file];
    let name = |p: &Option<std::path::PathBuf>| p.as_deref().and_then(Path::to_str).map(String::from);
    Ok(Anchor::new((name(&file.old_path), name(&file.new_path)), &lines))
}

/// Which lines of `path` the diff shows on `side`: "; it shows 10-15, 41-43".
fn shown(diff: &Diff, path: &str, side: Side) -> String {
    let of = |f: &&nyx_git::FileDiff| if side == Side::Old { f.old_path.as_deref() == Some(Path::new(path)) } else { f.new_path.as_deref() == Some(Path::new(path)) };
    let hunks = diff.files.iter().find(of).map(|f| f.hunks.as_slice()).unwrap_or_default();
    let ranges = hunks.iter().map(|h| if side == Side::Old { (h.old_start, h.old_count) } else { (h.new_start, h.new_count) });
    let ranges: Vec<String> = ranges.filter(|(_, n)| *n > 0).map(|(start, n)| format!("{start}-{}", start + n - 1)).collect();
    if ranges.is_empty() { String::new() } else { format!("; it shows {}", ranges.join(", ")) }
}

/// The anchor of lines of a file, as it is in what is reviewed.
fn in_file(repo: &Repo, comparison: &Comparison, at: &Snapshot, path: &str, range: (u32, u32)) -> Result<Anchor, String> {
    let content = match (comparison, &at.head) {
        (Comparison::Working, _) => repo.working_file(Path::new(path), MAX_FILE),
        (Comparison::Branch { .. }, Some(head)) => repo.file_at(head, Path::new(path), MAX_FILE),
        _ => return Err(not_yet(comparison, at)),
    };
    let content = content.map_err(|e| one_line(&e.to_string()))?.ok_or("there is no such file")?;
    if content.iter().take(8000).any(|&b| b == 0) {
        return Err("it is not a text file".into());
    }
    let content = String::from_utf8_lossy(&content);
    let lines = anchor::lines_of(&content, range).ok_or_else(|| format!("it has only {} lines", content.lines().count()))?;
    Ok(Anchor::new((None, None), &lines))
}

/// A reason as a binding takes it.
fn one_line(why: &str) -> String {
    why.chars().map(|c| if c.is_control() { ' ' } else { c }).take(120).collect()
}

/// Where the findings of a review are now.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    pub diff: Diff,
    /// For each finding, one for each of its locations.
    pub places: Vec<Vec<Resolution>>,
}

/// Read the diff of a review as it is now, and look for `items` in it. Those
/// of a file are looked for in the working tree.
pub fn check(repo: &Repo, comparison: &Comparison, at: &Snapshot, items: &[Arc<Item>]) -> Result<Checked, String> {
    let diff = diff_now(repo, comparison, at)?;
    // Many findings can be of a few files.
    let mut files: Vec<(&str, Option<String>)> = Vec::new();
    let mut places = Vec::with_capacity(items.len());
    for item in items {
        let mut found = Vec::with_capacity(item.bindings.len());
        for (i, (location, binding)) in item.finding.locations.iter().zip(&item.bindings).enumerate() {
            found.push(match (item.in_diff(i, &diff), binding) {
                (Some(place), _) => place,
                (None, Binding::Unavailable { reason }) => Resolution::Unavailable(reason.clone()),
                (None, Binding::Bound(anchor)) => {
                    let path = location.path();
                    let at = files.iter().position(|(p, _)| *p == path).unwrap_or_else(|| {
                        let content = repo.working_file(Path::new(path), MAX_FILE).ok().flatten();
                        files.push((path, content.map(|c| String::from_utf8_lossy(&c).into_owned())));
                        files.len() - 1
                    });
                    anchor.in_file(location, files[at].1.as_deref())
                }
            });
        }
        places.push(found);
    }
    Ok(Checked { diff, places })
}

#[cfg(test)]
mod tests;
