//! The reviews agents publish, as they come to the panel: those of the
//! repository it shows, for the screens (`Ctx::reviews`), and how many
//! findings are open, for the chip in the title bar. One that comes in the
//! background changes what the Review list holds and nothing else: not the
//! keys, the section or the page shown, nor which finding is selected, and
//! a list scrolled to some rows goes on showing those.

use nyx_review::{Change, Review, Reviews, Status};

use super::*;

impl Panel {
    /// The reviews are `all` now, of every repository, after `change`.
    /// Whether that is anything to this panel.
    pub fn show_reviews(&mut self, all: &Reviews, change: Option<&Change>) -> bool {
        self.reviews = Arc::clone(all);
        let now = self.reviews_here();
        let same = now.len() == self.env.reviews.len() && now.iter().zip(&self.env.reviews).all(|(a, b)| Arc::ptr_eq(a, b));
        if same {
            return false;
        }
        let kept = self.review_place();
        self.env.reviews = now;
        self.put_review_place(kept);
        // Also out of sight: nothing is kept of a review that is gone.
        self.with_section(Section::Review, |s, page, row, ctx| s.moved(page, row, ctx));
        if !self.open {
            return true;
        }
        if self.section == Section::Review {
            self.ensure_selection();
        } else if let Some(Change::Published { review, finding, first: true }) = change
            && let Some(item) = self.env.reviews.iter().find(|r| r.id == *review).and_then(|r| r.item(finding))
        {
            let title = item.finding.title.clone();
            self.notify("First finding (g r):", &title);
        }
        true
    }

    /// The findings of this repository's reviews that nobody said anything of
    /// yet; `None` with no review.
    pub fn findings(&self) -> Option<usize> {
        let open = |r: &Arc<Review>| r.items.iter().filter(|i| i.status() == Status::Open).count();
        (!self.env.reviews.is_empty()).then(|| self.env.reviews.iter().map(open).sum())
    }

    /// The reviews of the repository shown, the newest first.
    pub(super) fn reviews_here(&self) -> Vec<Arc<Review>> {
        if self.reviews.is_empty() {
            return Vec::new();
        }
        // A review names its repository with no link in the path.
        let Some(root) = self.env.repo.root.as_ref().and_then(|r| r.canonicalize().ok()) else {
            return Vec::new();
        };
        self.reviews.iter().rev().filter(|r| Path::new(&r.root) == root).cloned().collect()
    }

    /// What the Review list has selected, and the first row in its view with
    /// how far down that is, once it is scrolled.
    fn review_place(&self) -> (Option<String>, Option<(String, f32)>) {
        let i = Section::Review.index();
        let list = &self.stacks[i].frames()[0].list;
        let c = ctx(&self.env, &self.filters[i].text, self.narrow(), list, self.body_size());
        let id = |row: usize| self.screens[i].row_id(&Page::List, row, &c);
        let first = (list.top > 0.0).then(|| {
            let h = heights(&self.screens[i].view(&Page::List, &c));
            let shown = tops(&h).into_iter().zip(h).enumerate().filter(|(_, (y, h))| y + h > list.top);
            shown.into_iter().find_map(|(row, (y, _))| Some((id(row)?, y - list.top)))
        });
        (list.selected.and_then(id), first.flatten())
    }

    fn put_review_place(&mut self, (selected, first): (Option<String>, Option<(String, f32)>)) {
        let i = Section::Review.index();
        let mut list = self.stacks[i].frames()[0].list.clone();
        let c = ctx(&self.env, &self.filters[i].text, self.narrow(), &list, self.body_size());
        let row = |id: String| self.screens[i].row_of(&Page::List, &id, &c);
        let view = self.screens[i].view(&Page::List, &c);
        let h = heights(&view);
        let at = first.and_then(|(id, y)| Some(tops(&h)[row(id)?] - y));
        let selected = selected.and_then(row);
        list.selected = selected.or(list.selected);
        list.top = at.unwrap_or(list.top);
        list.clamp(&h, list_height(self.window.1, &view));
        self.stacks[i].frames_mut()[0].list = list;
    }
}
