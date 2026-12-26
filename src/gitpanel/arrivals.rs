//! The reviews agents publish, as they come to the panel: those of the
//! repository it shows, for the screens (`Ctx::reviews`), and how many
//! findings are left in those of the focused pane's, for the chip in the
//! title bar. One that comes in the background changes what the Review list
//! holds and nothing else: not the keys, the section or the page shown, nor
//! which finding is selected, and a list goes on showing the rows it shows.
//! The finding that is selected can leave the list, by a filter or with its
//! review: then the next one is, as nothing else takes a key.

use nyx_review::{Change, Review, Reviews};

use super::*;

/// Where the focused pane is, for the title bar: it tells of the reviews
/// there also while the panel is hidden, which follows nothing then.
#[derive(Default)]
pub(super) struct Near {
    dir: Option<PathBuf>,
    /// The top folder of its repository, with no link in the path, as a
    /// review names it.
    pub(super) root: Option<PathBuf>,
    reviews: Vec<Arc<Review>>,
}

/// What the Review list shows, before its rows are others.
struct ReviewPlace {
    /// The finding selected, and whether it is in view.
    selected: Option<(Option<String>, bool)>,
    /// The first row in view, and how far down that is.
    first: Option<(String, f32)>,
}

impl Panel {
    /// The reviews are `all` now, of every repository, after `change`.
    /// Whether that is anything to this panel.
    pub fn show_reviews(&mut self, all: &Reviews, change: Option<&Change>) -> bool {
        self.reviews = Arc::clone(all);
        self.near.reviews = self.reviews_of(self.near.root.as_deref());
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
            self.mention("First finding (g r):", &title);
        }
        true
    }

    /// The findings that still need the person, of the reviews of the focused
    /// pane's repository; `None` with no review.
    pub fn findings(&self) -> Option<usize> {
        let reviews = &self.near.reviews;
        (!reviews.is_empty()).then(|| reviews.iter().map(|r| r.left()).sum())
    }

    /// The focused pane is in `dir` now. All that a hidden panel is told of
    /// it: what it shows, and what was being written in it, stays as it is
    /// until it opens and follows.
    pub fn come_near(&mut self, dir: Option<&Path>) {
        let Some(dir) = dir.filter(|dir| self.near.dir.as_deref() != Some(dir)) else {
            return;
        };
        let root = self.root_at(dir).and_then(|r| r.canonicalize().ok());
        let reviews = self.reviews_of(root.as_deref());
        self.near = Near { dir: Some(dir.into()), root, reviews };
    }

    /// The directory of the focused pane may be another repository's by now.
    pub(super) fn look_near(&mut self, dir: Option<&Path>) {
        self.near.dir = None;
        self.come_near(dir);
    }

    /// The reviews of the repository shown, the newest first.
    pub(super) fn reviews_here(&self) -> Vec<Arc<Review>> {
        if self.reviews.is_empty() {
            return Vec::new();
        }
        // A review names its repository with no link in the path.
        self.reviews_of(self.env.repo.root.as_ref().and_then(|r| r.canonicalize().ok()).as_deref())
    }

    fn reviews_of(&self, root: Option<&Path>) -> Vec<Arc<Review>> {
        let of = |r: &&Arc<Review>| root.is_some_and(|root| Path::new(&r.root) == root);
        self.reviews.iter().rev().filter(of).cloned().collect()
    }

    /// What the Review list has selected, and the first row in its view, once
    /// it is scrolled or has one selected: at the top of a list that nobody
    /// is in, what is new shows.
    fn review_place(&self) -> ReviewPlace {
        let i = Section::Review.index();
        let list = &self.stacks[i].frames()[0].list;
        let c = ctx(&self.env, &self.filters[i].text, self.narrow(), list, self.body_size());
        let id = |row: usize| self.screens[i].row_id(&Page::List, row, &c);
        if list.selected.is_none() && list.top <= 0.0 {
            return ReviewPlace { selected: None, first: None };
        }
        let view = self.screens[i].view(&Page::List, &c);
        let h = heights(&view);
        let (tops, bottom) = (tops(&h), list.top + list_height(self.window.1, &view));
        let shows = |row: usize| h.get(row).is_some_and(|h| tops[row] + h > list.top && tops[row] < bottom);
        ReviewPlace {
            selected: list.selected.map(|row| (id(row), shows(row))),
            first: (0..h.len()).filter(|&row| shows(row)).find_map(|row| Some((id(row)?, tops[row] - list.top))),
        }
    }

    fn put_review_place(&mut self, was: ReviewPlace) {
        let i = Section::Review.index();
        let mut list = self.stacks[i].frames()[0].list.clone();
        let c = ctx(&self.env, &self.filters[i].text, self.narrow(), &list, self.body_size());
        let row = |id: String| self.screens[i].row_of(&Page::List, &id, &c);
        let view = self.screens[i].view(&Page::List, &c);
        let (h, room) = (heights(&view), list_height(self.window.1, &view));
        let at = was.first.and_then(|(id, y)| Some(tops(&h)[row(id)?] - y));
        list.top = at.unwrap_or(list.top);
        let Some((id, seen)) = was.selected else {
            list.clamp(&h, room);
            self.stacks[i].frames_mut()[0].list = list;
            return;
        };
        let now = id.and_then(row);
        list.selected = now.or(list.selected);
        list.clamp(&h, room);
        if now.is_none() {
            // The one after it, which is where it was.
            let mut next = list.clone();
            next.settle(1, &stops(&view), &h, room);
            list.selected = next.selected;
            if seen {
                list.reveal(&h, room);
            }
        }
        self.stacks[i].frames_mut()[0].list = list;
    }
}
