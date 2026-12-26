//! What agents publish with `nyx review`: `nyx_review::Service` decides what a
//! message does. Here the event loop hands it over, answers, and gives the
//! windows' Git panels the reviews as they are after it; and the "Review" chip
//! of the title bar goes to them.

use std::time::Instant;

use nyx_review::{Caller, Change};
use nyx_review::wire::Message;

use super::*;
use crate::gitpanel::Section;
use crate::gitpanel::findings::Terminal;

impl App {
    /// Do what `message` asks, which was sent at `asked`.
    pub(super) fn review_request(&mut self, message: Message, asked: Instant) -> instance::Answer {
        // As for `nyx web`: its sender was told that NyX is busy.
        if instance::too_late(asked, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        // `NYX_PANE` is only what the sender says: a review of a pane that is
        // not here would be nobody's.
        let caller = Caller { pane: message.pane, there: self.panes.contains_key(&message.pane.pane) };
        let done = self.reviews.handle(caller, message.request);
        if let Some(change) = &done.change {
            if let Change::Started(review) = change {
                self.review_panes.insert(review.clone(), message.pane.pane);
            }
            self.reviews_changed(change);
        }
        done.answer
    }

    /// Before the panel of `wid` is drawn: it knows the terminals its reviews were
    /// started in by the titles their tabs have now.
    pub(super) fn name_review_terminals(&mut self, wid: WindowId) {
        let shows = self.windows.get(&wid).is_some_and(|w| w.git.open && w.git.section() == Section::Review);
        if !shows || self.review_panes.is_empty() {
            return;
        }
        let tab = |pane: &u64| {
            let win = self.windows.get(&self.panes.get(pane)?.window)?;
            win.tabs.iter().find(|t| t.tree.contains(*pane)).map(|t| self.listed_title(t))
        };
        let all = self.review_panes.iter().map(|(review, pane)| Terminal { review: review.clone(), tab: tab(pane) }).collect();
        if let Some(win) = self.windows.get_mut(&wid) {
            win.git.show_terminals(all);
        }
    }

    /// A click on the "Review" chip: the Git panel on its Review section, or
    /// hidden again when that is what it shows.
    pub(super) fn toggle_review(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let shown = win.git.open && win.git.section() == Section::Review;
        if shown || !win.git.open {
            self.toggle_git(wid);
        }
        if shown {
            return;
        }
        self.git_takes_keys(wid);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.git.click_section(Section::Review);
        }
        self.mark_session();
        self.redraw(wid);
    }
}
