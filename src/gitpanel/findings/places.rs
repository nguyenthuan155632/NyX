//! From one finding to the next, from one of its places to the next, and
//! from a place to the editor. The panel only says where to: the app opens
//! the file and tells back what the editor made of the lines (`InEditor`).

use std::path::PathBuf;

use nyx_edit::reviewed::Reviewed;
use nyx_review::anchor::path_on;
use nyx_review::{FindingId, Location, Side};

use super::*;

/// A place of a finding: which of its locations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    pub review: ReviewId,
    pub finding: FindingId,
    /// An index in `Finding::locations`.
    pub location: usize,
}

/// What the person asks for about a review, which is the app's to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Show a place in the editor.
    Edit(Edit),
    /// The review goes, with all that is kept of it.
    Dismiss(ReviewId),
    /// Go to the terminal it was started in.
    Terminal(ReviewId),
    /// The lines of this place are at the other one now.
    Move(At, Location),
    /// What the person makes of findings, each of its review.
    Say(Vec<(ReviewId, Vec<FindingId>)>, Say),
    /// An agent is to be asked to repair findings: what they are, in a few
    /// words, and the text that asks for it.
    Repair { what: String, text: String, of: Repairs },
}

/// A place to show in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub at: At,
    /// The repository, and the file in it, as it is called by now.
    pub root: PathBuf,
    pub path: String,
    pub line: u32,
    /// The lines to mark if they are what was reviewed; `None` for lines that
    /// the file does not have: those from before the change, and those that
    /// have changed since.
    pub lines: Option<Reviewed>,
}

/// The terminal a review was started in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub review: ReviewId,
    /// What its tab is called; `None` once it is closed.
    pub tab: Option<String>,
}

/// What an editor said of a place it was asked to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InEditor {
    pub at: At,
    /// Its text, saved or not, has these lines as they were reviewed.
    pub same: bool,
}

impl Findings {
    /// The location of `item` that its page shows.
    pub(super) fn showing(&self, item: &Item) -> Option<usize> {
        self.open.at.filter(|&k| k < item.finding.locations.len()).or_else(|| item.finding.primary())
    }

    /// The finding `by` rows after the one of `page`, or of the selected row
    /// of the list. Those the filter leaves out are passed over.
    pub(super) fn next(&mut self, page: &Page, row: Option<usize>, by: isize, ctx: &Ctx) -> Reply {
        let row = match page {
            Page::List => self.finding_after(row, by, ctx),
            Page::Detail(id) => self.finding_after_id(id, by, ctx),
        };
        let Some((row, review, i)) = row else {
            return Reply::Handled;
        };
        match page {
            Page::List => Reply::Select(row),
            Page::Detail(_) => Reply::Turn(self.show(review, i, ctx)),
        }
    }

    /// The place `by` after the one shown, as far as there are any.
    pub(super) fn next_place(&mut self, id: &str, by: isize, ctx: &Ctx) {
        let k = find(id, ctx).and_then(|(r, i)| self.showing(&r.items[i]));
        if let Some(k) = k.and_then(|k| k.checked_add_signed(by)) {
            self.go_to_place(id, k, ctx);
        }
    }

    /// The finding `by` after the one of page `id`, of those that are
    /// together: what another reviewer says of it.
    pub(super) fn next_reviewer(&mut self, id: &str, by: isize, ctx: &Ctx) -> Reply {
        let Some((review, i)) = find(id, ctx) else {
            return Reply::Handled;
        };
        let all = self.together(review, i, ctx);
        let to = all.iter().position(|&m| m == i).and_then(|at| at.checked_add_signed(by));
        to.map_or(Reply::Handled, |to| self.go_to_reviewer(id, to, ctx))
    }

    /// Number `k` of those that are together with the finding of page `id`.
    pub(super) fn go_to_reviewer(&mut self, id: &str, k: usize, ctx: &Ctx) -> Reply {
        let to = find(id, ctx).and_then(|(review, i)| Some((review, *self.together(review, i, ctx).get(k)?, i)));
        match to {
            Some((review, to, i)) if to != i => Reply::Turn(self.show(review, to, ctx)),
            _ => Reply::Handled,
        }
    }

    pub(super) fn go_to_place(&mut self, id: &str, k: usize, ctx: &Ctx) {
        let Some((review, i)) = find(id, ctx) else {
            return;
        };
        let item = &review.items[i];
        if k < item.finding.locations.len() && self.showing(item) != Some(k) {
            self.open.at = Some(k);
            self.open.top = 0.0;
            self.mark(ctx);
        }
    }

    /// `d`: both sides of the diff beside each other, or one under the other.
    pub(super) fn turn_split(&mut self) {
        self.split = !self.split;
        self.open.pane.split = self.split;
    }

    /// `u`: the lines offered are the ones that moved.
    pub(super) fn take_offer(&mut self, id: &str, ctx: &Ctx) -> Reply {
        let Some((review, i)) = find(id, ctx) else {
            return Reply::Handled;
        };
        let item = &review.items[i];
        let Some(offer) = self.showing(item).and_then(|k| self.offer(review, i, k)) else {
            return Reply::Handled;
        };
        let at = At { review: review.id.clone(), finding: item.id(), location: offer.location };
        Reply::Command(Command::Review(Ask::Move(at, offer.to.clone())))
    }

    /// `o`: the place shown, in the editor.
    pub(super) fn edit(&self, id: &str, ctx: &Ctx) -> Reply {
        let to = find(id, ctx).and_then(|(review, i)| self.edit_of(review, i));
        to.map_or(Reply::Handled, |to| Reply::Command(Command::Review(Ask::Edit(to))))
    }

    fn edit_of(&self, review: &Review, i: usize) -> Option<Edit> {
        let item = &review.items[i];
        let k = self.showing(item)?;
        let (location, anchor) = (item.location(k)?, item.anchor(k));
        let (start, end) = location.range();
        let mut path = location.path().to_string();
        let mut line = start;
        if let Some(side) = location.side() {
            // The file as it is called now, and for a line that is gone the
            // one that took its place.
            let diff = self.reads.get(&review.id).and_then(|r| r.diff.as_deref());
            let file = match (self.place(review, i, k), diff) {
                (Some(Resolution::Resolved(Place::Diff(p))), Some(diff)) => diff.files.get(p.file).map(|f| (f, p)),
                _ => None,
            };
            let now = file.and_then(|(f, _)| path_on(f, Side::New)).or_else(|| anchor?.path_on(Side::New));
            if let Some(now) = now {
                path = now.to_string();
            }
            if side == Side::Old
                && let Some((f, p)) = file
                && let Some(lines) = f.hunks.get(p.hunk).map(|h| h.lines.as_slice())
            {
                let from = p.lines.start.min(lines.len());
                let after = lines[from..].iter().find_map(|l| l.new_line);
                line = after.or_else(|| lines[..from].iter().rev().find_map(|l| l.new_line)).unwrap_or(1);
            }
        }
        // Lines that are known not to be there are not looked for either.
        let there = !matches!(self.place(review, i, k), Some(Resolution::Stale | Resolution::Unavailable(_)));
        let digest = anchor.filter(|_| there && location.side() != Some(Side::Old)).and_then(|a| u64::from_str_radix(&a.digest, 16).ok());
        let at = At { review: review.id.clone(), finding: item.id(), location: k };
        Some(Edit { at, root: PathBuf::from(&review.root), path, line, lines: digest.map(|digest| Reviewed { start, end, digest }) })
    }
}
