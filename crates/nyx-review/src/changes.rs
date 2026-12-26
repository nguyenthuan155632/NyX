//! What was changed since a review began, seen from one of its findings: in
//! the lines the finding is about, elsewhere in their files, and in other
//! files. That says where a repair may be, not that it is one: which change
//! mends what nobody knows from a diff. So what cannot be told is said, and a
//! change that has nothing to do with the finding is never shown as its own.
//!
//! What it is compared with is the commit the review began at. Whether a
//! server serves any of it is another question, which only the server answers
//! ([`proof`](crate::proof)).

use nyx_git::{Diff, DiffLimits, FileDiff, LineKind, Repo};
use serde_json::{Value, json};

use crate::anchor::{self, fingerprint};
use crate::finding::Side;
use crate::item::Item;
use crate::review::{Comparison, Review, short};

/// How near to a finding a change is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Near {
    /// In its lines, or right before or after them.
    Lines,
    /// In a file of it.
    File,
    /// In another file.
    Elsewhere,
}

impl Near {
    pub fn name(self) -> &'static str {
        match self {
            Near::Lines => "lines",
            Near::File => "file",
            Near::Elsewhere => "elsewhere",
        }
    }
}

/// A file that changed, or a place in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub near: Near,
    /// As it is called now, or was when it is gone.
    pub path: String,
    /// The lines there now, from the first to the last; `None` when they are
    /// gone, and for all of a file.
    pub lines: Option<(u32, u32)>,
    pub added: usize,
    pub removed: usize,
}

/// See the module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    /// The commit it is compared with.
    pub since: String,
    /// The nearest first.
    pub all: Vec<Changed>,
    /// Why it is not sure what is a repair of the finding; empty when what
    /// is in its lines came after the review began.
    pub unsure: Vec<String>,
}

/// What changed in `repo` since `review` began, from `item`.
pub fn since(repo: &Repo, review: &Review, item: &Item) -> Result<Changes, String> {
    let at = &review.snapshot;
    let since = at.head.as_deref().ok_or("the review began before the first commit, so there is nothing to compare with")?;
    if repo.resolve(since).is_err() {
        return Err(format!("the commit the review began at, {}, is not in this repository", short(since)));
    }
    let diff = repo.diff_since(since, DiffLimits::default()).map_err(|e| e.to_string())?;
    let mut unsure = Vec::new();
    if matches!(review.comparison, Comparison::Working | Comparison::Staged) && at.fingerprint.as_ref().is_some_and(|f| *f != fingerprint(&Diff::default())) {
        unsure.push(format!("there were changes since {} already when the review began, and they are among these", short(since)));
    }
    if let Comparison::Commit { commit } = &review.comparison
        && commit != since
    {
        unsure.push(format!("the lines of the finding are those of {}, and these changes are counted from {}", short(commit), short(since)));
    }
    if item.finding.locations.is_empty() {
        unsure.push("the finding names no lines, so nothing says which of these are about it".into());
    } else if (0..item.finding.locations.len()).all(|i| item.anchor(i).is_none()) {
        unsure.push("the lines of the finding were not there when it came in".into());
    }
    if diff.truncated {
        unsure.push("there is more than is read of a diff, and the rest is not here".into());
    }
    let mut all: Vec<Changed> = diff.files.iter().flat_map(|f| of_file(f, item)).collect();
    all.sort_by_key(|c| c.near);
    if !all.is_empty() && !item.finding.locations.is_empty() && !all.iter().any(|c| c.near == Near::Lines) {
        unsure.push("none of these is in the lines of the finding: a repair can be elsewhere, and what is elsewhere can be something else".into());
    }
    Ok(Changes { since: since.into(), all, unsure })
}

/// What changed in `file`: each place, when `item` has lines in it, else all
/// of it as one.
fn of_file(file: &FileDiff, item: &Item) -> Vec<Changed> {
    let (old, new) = (anchor::path_on(file, Side::Old), anchor::path_on(file, Side::New));
    let path = new.or(old).unwrap_or_default().to_string();
    // Lines are counted as they were when the review began, which is the old
    // side here. Those that a diff had removed by then are on neither.
    let mine: Vec<(u32, u32)> = (0..item.finding.locations.len())
        .filter(|&i| item.anchor(i).is_some())
        .filter_map(|i| item.finding.locations.get(i))
        .filter(|l| [old, new].contains(&Some(l.path())) && l.side() != Some(Side::Old))
        .map(|l| l.range())
        .collect();
    let places = places(file);
    let all = Changed { near: Near::Elsewhere, path: path.clone(), lines: None, added: places.iter().map(|p| p.added).sum(), removed: places.iter().map(|p| p.removed).sum() };
    if mine.is_empty() {
        return vec![all];
    }
    if places.is_empty() {
        return vec![Changed { near: Near::File, ..all }];
    }
    let near = |p: &Edit| mine.iter().any(|&(start, end)| p.from <= end + 1 && p.to + 1 >= start);
    places.iter().map(|p| Changed { near: if near(p) { Near::Lines } else { Near::File }, path: path.clone(), lines: p.now, added: p.added, removed: p.removed }).collect()
}

/// Lines that changed with none between them that did not.
struct Edit {
    /// The first and the last line it took the place of, on the old side; for
    /// lines that were only added the one before them, and the one after.
    from: u32,
    to: u32,
    now: Option<(u32, u32)>,
    added: usize,
    removed: usize,
}

fn places(file: &FileDiff) -> Vec<Edit> {
    let mut all = Vec::new();
    for hunk in &file.hunks {
        // A hunk that only adds counts the line before it.
        let mut old = if hunk.old_count == 0 { hunk.old_start + 1 } else { hunk.old_start };
        let mut open: Option<Edit> = None;
        for line in &hunk.lines {
            if line.kind == LineKind::Context {
                all.extend(open.take());
                old += 1;
                continue;
            }
            let edit = open.get_or_insert(Edit { from: old, to: old.saturating_sub(1), now: None, added: 0, removed: 0 });
            if line.kind == LineKind::Removed {
                (edit.to, edit.removed) = (old, edit.removed + 1);
                old += 1;
            } else if let Some(n) = line.new_line {
                edit.now = Some((edit.now.map_or(n, |(first, _)| first), n));
                edit.added += 1;
            }
        }
        all.extend(open);
    }
    all
}

impl Changes {
    pub fn json(&self) -> Value {
        let one = |c: &Changed| json!({ "near": c.near.name(), "path": c.path, "lines": c.lines, "added": c.added, "removed": c.removed });
        json!({ "since": self.since, "unsure": self.unsure, "changes": self.all.iter().map(one).collect::<Vec<_>>() })
    }

    /// What it is compared with, then a line for each change, its columns
    /// split by tabs, and what is not sure.
    pub fn text(&self) -> String {
        let mut lines = vec![format!("since {}: {}", short(&self.since), if self.all.is_empty() { "nothing changed".into() } else { count(self.all.len()) })];
        lines.extend(self.all.iter().map(|c| {
            let at = match c.lines {
                Some((from, to)) if from == to => format!(":{from}"),
                Some((from, to)) => format!(":{from}-{to}"),
                None => String::new(),
            };
            format!("{}\t{}{at}\t+{} -{}", c.near.name(), c.path, c.added, c.removed)
        }));
        lines.extend(self.unsure.iter().map(|why| format!("unsure\t{why}")));
        lines.join("\n")
    }
}

fn count(n: usize) -> String {
    if n == 1 { "1 change".into() } else { format!("{n} changes") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::tests::{Work, file, text};
    use crate::source::{What, begin, bind};
    use crate::store::tests::{ME, finding, new};
    use crate::{Finding, Location, NewReview, Store};

    /// A review of what `w` is now with a finding at `locations`.
    fn review(w: &Work, locations: Vec<Location>) -> Review {
        let repo = w.repo();
        let (comparison, snapshot) = begin(&repo, &What::Working).unwrap();
        let f = Finding { locations, ..finding("checkout.single-order", 1, "Two orders").0 };
        let bound = bind(&repo, &comparison, &snapshot, &f).unwrap();
        let mut store = Store::default();
        let id = store.start(ME, NewReview { comparison, snapshot, ..new() }).unwrap();
        store.publish(ME, &id, f, bound.bindings).unwrap();
        Review::clone(store.get(&id).unwrap())
    }

    fn told(w: &Work, review: &Review) -> String {
        let text = since(&w.repo(), review, &review.items[0]).unwrap().text();
        text.split_once('\n').map_or(text.clone(), |(_, rest)| rest.into())
    }

    #[test]
    fn a_change_in_the_lines_of_a_finding_is_told_from_the_others() {
        let w = Work::new("changes-near");
        w.commit("shop.py", &text(60, &[]));
        w.commit("other.py", &text(5, &[]));
        let r = review(&w, vec![file("shop.py", 20, 22)]);
        let at = w.git(&["rev-parse", "--short=7", "HEAD"]);
        assert_eq!(since(&w.repo(), &r, &r.items[0]).unwrap().text(), format!("since {at}: nothing changed"));
        // One of them is committed: it is one all the same.
        w.commit("shop.py", &text(60, &[(21, "if (sent) return;\nsent += 1;"), (50, "else")]));
        w.write("other.py", &text(5, &[(2, "x")]));
        w.write("notes.md", "a\nb\n");
        assert_eq!(told(&w, &r), "lines\tshop.py:21-22\t+2 -1\nfile\tshop.py:51\t+1 -1\nelsewhere\tother.py\t+1 -1\nelsewhere\tnotes.md\t+2 -0");
        let json = since(&w.repo(), &r, &r.items[0]).unwrap().json();
        assert_eq!((&json["unsure"], &json["changes"][0]["near"], &json["changes"][0]["lines"]), (&serde_json::json!([]), &serde_json::json!("lines"), &serde_json::json!([21, 22])));
    }

    #[test]
    fn a_line_put_right_before_or_after_is_near_and_one_farther_off_is_not() {
        let w = Work::new("changes-edge");
        w.commit("shop.py", &text(60, &[]));
        let r = review(&w, vec![file("shop.py", 20, 22)]);
        for (at, near) in [(18, "file"), (19, "lines"), (22, "lines"), (23, "file")] {
            // Another line after line `at`.
            w.write("shop.py", &text(60, &[(at, &format!("line {at}\nnew"))]));
            assert!(told(&w, &r).starts_with(&format!("{near}\tshop.py:{}\t+1 -0", at + 1)), "{at}: {}", told(&w, &r));
        }
    }

    #[test]
    fn what_cannot_be_told_is_said() {
        let w = Work::new("changes-unsure");
        w.commit("shop.py", &text(60, &[]));
        let nowhere = review(&w, Vec::new());
        let there = review(&w, vec![file("shop.py", 20, 22)]);
        w.write("shop.py", &text(60, &[(50, "x")]));
        assert_eq!(told(&w, &nowhere), "elsewhere\tshop.py\t+1 -1\nunsure\tthe finding names no lines, so nothing says which of these are about it");
        assert!(told(&w, &there).ends_with("\nunsure\tnone of these is in the lines of the finding: a repair can be elsewhere, and what is elsewhere can be something else"));
        // Something was changed already when this one began.
        let late = review(&w, vec![file("shop.py", 20, 22)]);
        w.write("shop.py", &text(60, &[(21, "y"), (50, "x")]));
        let said = told(&w, &late);
        assert!(said.starts_with("lines\tshop.py:21\t+1 -1\nfile\tshop.py:50") && said.contains("\nunsure\tthere were changes since") && said.ends_with("already when the review began, and they are among these"), "{said}");
        let mut gone = late.clone();
        gone.snapshot.head = Some("0123456789012345678901234567890123456789".into());
        assert!(since(&w.repo(), &gone, &gone.items[0]).unwrap_err().contains("0123456, is not in this repository"));
    }
}
