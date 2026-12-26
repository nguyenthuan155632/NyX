//! Where the person is in the panel, to come back to: a finding is followed
//! into an editor, and one key goes back to the page it was followed from,
//! as it was. And what the editors said of the lines they were asked to
//! show, for that page.

use super::findings::{At, InEditor};
use super::screen::Seen;
use super::*;

/// See the module.
#[derive(Clone, Debug)]
pub struct Spot {
    expanded: bool,
    section: Section,
    page: Page,
    list: ListState,
    seen: Option<Seen>,
}

impl Panel {
    /// Where the person is now.
    pub fn spot(&self) -> Spot {
        let i = self.section.index();
        let frame = self.stacks[i].top();
        let c = ctx(&self.env, self.filter_of(i, &frame.page), self.narrow(), &frame.list, self.body_size());
        // A page that takes the whole window widens the panel by itself.
        let expanded = self.full_restore.unwrap_or(self.expanded);
        Spot { expanded, section: self.section, page: frame.page.clone(), list: frame.list.clone(), seen: self.screens[i].seen(&frame.page, &c) }
    }

    /// Back to `spot`, with the keys. The panel opens for it.
    pub fn return_to(&mut self, spot: &Spot) {
        if !self.open {
            self.toggle();
        }
        self.focused = true;
        self.expanded = spot.expanded;
        self.full_restore = None;
        self.go(spot.section);
        let stack = &mut self.stacks[spot.section.index()];
        if stack.top().page != spot.page {
            while stack.pop() {}
            if spot.page != Page::List {
                stack.push(spot.page.clone());
            }
        }
        stack.top_mut().list = spot.list.clone();
        self.sync_full();
        if let Some(seen) = &spot.seen {
            self.with_screen(|s, page, _, ctx| s.see(page, seen, ctx));
            self.list_follows_page(spot.section);
        }
    }

    /// The list under the page of `section` is on the row of that page, for
    /// when the person goes back to it.
    pub(super) fn list_follows_page(&mut self, section: Section) {
        let i = section.index();
        let Page::Detail(id) = self.stacks[i].top().page.clone() else {
            return;
        };
        let mut list = self.stacks[i].frames()[0].list.clone();
        let c = ctx(&self.env, &self.filters[i].text, self.narrow(), &list, self.body_size());
        let Some(row) = self.screens[i].row_of(&Page::List, &id, &c) else {
            return;
        };
        let view = self.screens[i].view(&Page::List, &c);
        list.selected = Some(row);
        list.reveal(&heights(&view), list_height(self.window.1, &view));
        self.stacks[i].frames_mut()[0].list = list;
    }

    /// What the editors say of the findings' lines is `all` now; whether
    /// that is anything new.
    pub fn show_in_editor(&mut self, all: &[InEditor]) -> bool {
        let new = self.env.in_editor != all;
        if new {
            self.env.in_editor = all.to_vec();
        }
        new
    }

    /// The panel knows that the lines of `at` are not there any more.
    pub fn lost(&self, at: &At) -> bool {
        let i = Section::Review.index();
        let frame = self.stacks[i].top();
        let c = ctx(&self.env, self.filter_of(i, &frame.page), self.narrow(), &frame.list, self.body_size());
        self.screens[i].lost(at, &c)
    }
}
