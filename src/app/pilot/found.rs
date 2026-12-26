//! The mark on the finding the person has before them. The place is the one
//! that the page of a finding in the Git panel shows, or the one followed into
//! an editor last, so it changes only when the person goes to another. It has
//! one mark: in the editor that has its lines, else in the diff.
//!
//! Where the mark is, is looked up for every frame in what has the lines now:
//! the panel tells its own diff, and the editor what it has marked itself.
//! Nothing else says where to put one. An answer that comes late changes
//! nothing here, and a mark does not outlive its page, its pane, its editor or
//! the text that was reviewed. It takes no key, no click and nothing from the
//! draft, and has no time of its own at which to draw.

use super::*;
use crate::app::following::Following;
use crate::gitpanel::findings::{At, Lit, says};
use ui::pilotbar::Found;

impl App {
    /// The mark in `win` now.
    pub(in crate::app) fn found_view(&self, win: &Win) -> Option<Found> {
        let before = win.chrome.as_ref().and_then(|(key, _)| key.found.as_ref());
        let of = |at: &At| {
            let reviews = self.reviews.reviews();
            let review = reviews.iter().find(|r| r.id == at.review)?;
            Some(says(review, review.items.iter().find(|i| i.is(&at.finding))?))
        };
        found_in(win.surfaces(&self.panes), &self.following, of, before, Instant::now())
    }
}

/// The mark in the window that `on` is of. `says` has the reviewer of a
/// finding and what it is called, and `before` is the mark that was drawn last.
pub(in crate::app) fn found_in(
    on: Surfaces,
    following: &Following,
    says: impl Fn(&At) -> Option<(String, String)>,
    before: Option<&Found>,
    now: Instant,
) -> Option<Found> {
    let page = on.git.and_then(|git| git.lit());
    let mut editors = following.marked(|pane| on.rects.iter().any(|(id, _)| *id == pane)).into_iter();
    let editor = match &page {
        Some(lit) => editors.find(|m| *m.at == lit.at),
        None => editors.next(),
    };
    if let Some(m) = editor {
        match sources::marked(on, m.pane, m.by, now) {
            Look::Shown(outline) => return Some(mark(m.at, says(m.at)?, outline)),
            // Its pane keeps the last frame, and so does the mark on that.
            Look::Changing => return before.filter(|f| f.at == *m.at && f.on == Layer::Panes).cloned(),
            Look::Away | Look::Gone => {}
        }
    }
    on_page(page?.as_ref())
}

/// The mark in the diff of a finding's page, while its lines are in view.
fn on_page(lit: &Lit) -> Option<Found> {
    Some(mark(&lit.at, (lit.who.clone(), lit.words.clone()), sources::in_panel(lit.area, &lit.rows)?))
}

fn mark(at: &At, (who, words): (String, String), o: Outline) -> Found {
    Found { at: at.clone(), who, words, rows: o.rows, pane: o.pane, on: o.on }
}

#[cfg(test)]
pub(in crate::app) mod tests;
