//! The place of a finding that its page shows, for the mark on it (see
//! `crate::app::pilot::found`): whose finding that is, what it says, and
//! where its lines are in the diff under its words. It is told anew from what
//! the page holds whenever that changes, so nothing that comes late can move
//! it, and there are no lines where the diff is not known to have them as
//! they were reviewed.

use super::*;
use crate::gitpanel::pointing::Frame;
use crate::scene::Rect;
use crate::ui::git::Body;
use crate::ui::git::finding::{self, Under};

/// See the module.
#[derive(Clone, Debug, PartialEq)]
pub struct Lit {
    pub at: At,
    /// The reviewer.
    pub who: String,
    pub words: String,
    /// Where the diff scrolls: none of its lines is seen outside of it.
    pub area: Rect,
    /// Those of its lines that are in view: the text of each, and the room of
    /// its row. None while the lines are scrolled away, are not as they were
    /// reviewed, or have something over them.
    pub rows: Vec<(Rect, Rect)>,
}

/// Whose finding `item` of `review` is, and what a mark says for it.
pub fn says(review: &Review, item: &Item) -> (String, String) {
    (review.agent(item).unwrap_or("Agent").to_string(), item.finding.title.clone())
}

impl Lit {
    /// Without the lines that `over` lies over.
    pub(in crate::gitpanel) fn under(mut self, over: Rect) -> Lit {
        self.rows.retain(|(_, row)| row.y >= over.y + over.h - 0.5 || row.y + row.h <= over.y + 0.5);
        self
    }
}

impl Findings {
    pub(super) fn lit_on(&self, page: &Page, frame: &Frame, ctx: &Ctx) -> Option<Lit> {
        let Page::Detail(id) = page else {
            return None;
        };
        let (review, i) = find(id, ctx)?;
        let item = &review.items[i];
        let k = self.showing(item)?;
        let (who, words) = says(review, item);
        let mut lit = Lit { at: At { review: review.id.clone(), finding: item.id(), location: k }, who, words, area: Rect::default(), rows: Vec::new() };
        // What is marked in the diff is this place, and not one before it.
        let is_marked = self.open.id == *id && self.open.target.as_ref().is_some_and(|(at, location)| *at == k && item.location(k) == Some(location));
        if let Body::Finding(view) = &frame.view.body
            && matches!(view.under, Some(Under::Diff(_)))
            && is_marked
        {
            lit.area = finding::below(frame.areas.list, view, frame.s);
            lit.rows = self.open.pane.marked_lines(lit.area, frame.s, ctx.mono).into_iter().map(|p| (p.text, p.row)).collect();
        }
        Some(lit)
    }
}
