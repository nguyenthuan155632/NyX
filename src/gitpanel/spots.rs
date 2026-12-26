//! Where the person is in the panel, to come back to: a finding is followed
//! into an editor, and one key goes back to the page it was followed from,
//! as it was. And what the editors said of the lines they were asked to
//! show, for that page.

use super::findings::{At, InEditor, Repairs, Terminal};
use super::screen::Seen;
use super::*;

/// See the module.
#[derive(Clone, Debug)]
pub struct Spot {
    /// The repository, by its top folder with no link in the path.
    root: Option<PathBuf>,
    expanded: bool,
    section: Section,
    page: Page,
    list: ListState,
    seen: Option<Seen>,
}

impl Spot {
    /// The repository, by the name of its folder.
    pub fn place(&self) -> String {
        self.root.as_ref().and_then(|r| r.file_name()).map_or_else(|| "another repository".into(), |n| n.to_string_lossy().into_owned())
    }
}

impl Panel {
    /// Where the person is now.
    pub fn spot(&self) -> Spot {
        let i = self.section.index();
        let frame = self.stacks[i].top();
        let c = ctx(&self.env, self.filter_of(i, &frame.page), self.narrow(), &frame.list, self.body_size());
        // A page that takes the whole window widens the panel by itself.
        let expanded = self.full_restore.unwrap_or(self.expanded);
        let root = self.env.repo.root.as_ref().and_then(|r| r.canonicalize().ok());
        Spot { root, expanded, section: self.section, page: frame.page.clone(), list: frame.list.clone(), seen: self.screens[i].seen(&frame.page, &c) }
    }

    /// The focused pane is in the repository of `spot`, so the panel can go
    /// back there. In another one its page would be of something else.
    pub fn has(&self, spot: &Spot) -> bool {
        self.near.root == spot.root
    }

    /// Back to `spot`, with the keys. The panel opens for it, and nothing
    /// that was opened over the page since stays there. It has to follow the
    /// repository of `spot` by now: with another one, all pages go.
    pub fn return_to(&mut self, spot: &Spot) {
        if !self.open {
            self.toggle();
        }
        self.focused = true;
        (self.dialog, self.sheet) = (None, None);
        self.close_menus();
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

    /// The reviews were started in the terminals `all`; whether that is
    /// anything new.
    pub fn show_terminals(&mut self, all: Vec<Terminal>) -> bool {
        let new = self.env.terminals != all;
        self.env.terminals = all;
        new
    }

    /// The panel knows that the lines of `at` are not there any more. One
    /// that is hidden reads nothing, so what it knows can be long over.
    pub fn lost(&self, at: &At) -> bool {
        self.of_reviews(|screen, c| screen.lost(at, c)).unwrap_or(false)
    }

    /// The request to repair the findings `of`, made again: what they are, and
    /// its text. `None` when the panel does not know all of them as they are now.
    pub fn ask_again(&self, of: &Repairs) -> Option<(String, String)> {
        self.of_reviews(|screen, c| screen.ask_again(of, c)).flatten()
    }

    /// What the screen of the reviews says, unless the panel is hidden.
    fn of_reviews<T>(&self, says: impl FnOnce(&dyn Screen, &Ctx) -> T) -> Option<T> {
        let i = Section::Review.index();
        let frame = self.stacks[i].top();
        let c = ctx(&self.env, self.filter_of(i, &frame.page), self.narrow(), &frame.list, self.body_size());
        self.open.then(|| says(&*self.screens[i], &c))
    }
}
