//! The Review section: what agents found in this repository and published
//! with `nyx review` (`nyx_review`), and one of it opened over the lines
//! it is about. Nothing here is GitHub's: a pull request's review, its
//! comments and what was viewed of it are `review`'s.
//!
//! The reviews come with `Ctx::reviews`, as they are now. Where a finding
//! is comes from the diff as it is now, read by a job that ties every
//! finding to its lines again (`nyx_review::source::check`). Until that is
//! answered, and wherever those lines are not what they were, nothing is
//! marked. Only the reviews in view are read, and only while they are.

mod page;
mod rows;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use nyx_git::Diff;
use nyx_review::{Item, Place, Resolution, Review, ReviewId, Target, source};

use super::diffpane::DiffPane;
use super::list::Page;
use super::screen::{Command, Ctx, Reply, Screen};
use super::worker::{DIFF, Done, Job};
use super::{BANNER, Key, Mods};
use crate::ui::git::ScreenView;

/// The notice's button (`git init`), a finding's Show, and its page's way
/// back and the whole of its words.
pub const ACT_NOTICE: u8 = 0;
pub const ACT_SHOW: u8 = 1;
pub const ACT_BACK: u8 = 2;
pub const ACT_WORDS: u8 = 3;

const CHECK: &str = "review_check";

/// Where the findings of a review were when its diff was last read.
struct Read {
    of: Arc<Review>,
    places: Result<Vec<Vec<Resolution>>, String>,
    /// Of the review whose finding is open.
    diff: Option<Arc<Diff>>,
    /// Nothing changed since, as far as the panel knows.
    fresh: bool,
}

type Answer = Vec<(Arc<Review>, Result<source::Checked, String>)>;

/// The finding opened last.
#[derive(Default)]
struct Open {
    /// Its page (`id_of`).
    id: String,
    pane: DiffPane,
    /// What `pane` has marked: another place is revealed, the same one
    /// stays where it was scrolled to.
    target: Option<Target>,
    /// The words take the whole page, and the keys that scroll.
    words: bool,
    /// The words, scrolled this far, in points.
    top: f32,
}

#[derive(Default)]
pub struct Findings {
    reads: HashMap<ReviewId, Read>,
    /// The reviews of the job that is out.
    asked: Vec<Arc<Review>>,
    open: Open,
}

/// The id of a finding, of its row and its page.
fn id_of(review: &Review, item: &Item) -> String {
    format!("{}/{}", review.id, item.finding.id)
}

/// The finding `id` is of, where it is now.
fn find<'a>(id: &str, ctx: &Ctx<'a>) -> Option<(&'a Arc<Review>, usize)> {
    // The id of a review has no "/", that of a finding may.
    let (review, finding) = id.split_once('/')?;
    let review = ctx.reviews.iter().find(|r| r.id.to_string() == review)?;
    Some((review, review.items.iter().position(|i| i.finding.id == finding)?))
}

impl Findings {
    /// Where the locations of finding `i` of `review` are. `None` when that
    /// is not known: not read yet, not since the finding changed, or it
    /// could not be read.
    fn places(&self, review: &Review, i: usize) -> Option<&[Resolution]> {
        let read = self.reads.get(&review.id)?;
        let same = read.of.items.get(i).zip(review.items.get(i)).is_some_and(|(a, b)| Arc::ptr_eq(a, b));
        read.places.as_ref().ok().filter(|_| same)?.get(i).map(Vec::as_slice)
    }

    /// Where the location that stands for finding `i` is.
    fn primary(&self, review: &Review, i: usize) -> Option<&Resolution> {
        self.places(review, i)?.get(review.items.get(i)?.finding.primary()?)
    }

    /// Why the diff of `review` could not be read.
    fn error(&self, review: &Review) -> Option<&str> {
        self.reads.get(&review.id)?.places.as_ref().err().map(String::as_str)
    }

    /// Read the diff of the reviews in view that were not read as they are
    /// now, unless that is under way.
    fn look(&mut self, page: &Page, ctx: &Ctx) {
        if !ctx.here || ctx.repo.root.is_none() {
            return;
        }
        let wanted: Vec<&Arc<Review>> = match page {
            Page::Detail(id) => find(id, ctx).map(|(r, _)| r).into_iter().collect(),
            Page::List => rows::in_view(ctx.reviews, ctx.top, ctx.room),
        };
        let known = |w: &Arc<Review>| self.reads.get(&w.id).is_some_and(|r| r.fresh && Arc::ptr_eq(&r.of, w) && (*page == Page::List || r.diff.is_some() || r.places.is_err()));
        let mut ask: Vec<Arc<Review>> = wanted.into_iter().filter(|w| !w.items.is_empty() && !known(w)).cloned().collect();
        let has = |list: &[Arc<Review>], r: &Arc<Review>| list.iter().any(|a| Arc::ptr_eq(a, r));
        if ask.iter().all(|r| has(&self.asked, r)) {
            return;
        }
        // Only the last job asked is answered: what is still out goes with it.
        for r in &self.asked {
            if has(ctx.reviews, r) && !has(&ask, r) {
                ask.push(Arc::clone(r));
            }
        }
        self.asked = ask.clone();
        let read = move |repo: &nyx_git::Repo| -> Result<Answer, nyx_git::Error> {
            let check = |r: Arc<Review>| {
                let checked = source::check(repo, &r.comparison, &r.snapshot, None, &r.items);
                (r, checked)
            };
            Ok(ask.into_iter().map(check).collect())
        };
        ctx.run(Job::on_repo(DIFF, CHECK, read).coalesced());
    }

    /// The files may have changed: what is in view is read again, the rest
    /// when it comes into view.
    fn again(&mut self, page: &Page, ctx: &Ctx) {
        self.asked.clear();
        for r in self.reads.values_mut() {
            r.fresh = false;
        }
        self.look(page, ctx);
    }

    /// Mark the lines of the finding opened in its diff, as last read.
    fn mark(&mut self, ctx: &Ctx) {
        let Some((review, i)) = find(&self.open.id, ctx) else {
            return;
        };
        let Some(Resolution::Resolved(Place::Diff(place))) = self.primary(review, i).cloned() else {
            return;
        };
        let Some(diff) = self.reads.get(&review.id).and_then(|r| r.diff.clone()) else {
            return;
        };
        let item = &review.items[i];
        let target = item.finding.primary().and_then(|k| review.target(item, k));
        let room = self.split(review, i, ctx).diff;
        let reveal = self.open.target != target;
        self.open.target = target;
        self.open.pane.show_marked(diff, place, reveal, (ctx.width, room, ctx.mono));
    }
}

impl Screen for Findings {
    fn view(&self, page: &Page, ctx: &Ctx) -> ScreenView {
        match page {
            Page::List => self.list_view(ctx),
            Page::Detail(id) => self.page_view(id, ctx),
        }
    }

    fn open(&mut self, page: &Page, row: usize, ctx: &Ctx) -> Option<Page> {
        let (review, i) = rows::finding(ctx.reviews, row).filter(|_| *page == Page::List)?;
        let id = id_of(review, &review.items[i]);
        let page = Page::Detail(id.clone());
        self.open = Open { id, ..Open::default() };
        // What is known shows at once; it is read again meanwhile.
        self.mark(ctx);
        self.again(&page, ctx);
        Some(page)
    }

    fn key(&mut self, page: &Page, _row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if ctx.repo.root.is_none() {
            return match key {
                Key::Enter if m.cmd && !m.shift && !m.alt && !m.ctrl && ctx.repo.dir.is_some() => Reply::Command(Command::InitRepo),
                _ => Reply::Ignored,
            };
        }
        if m.cmd {
            return Reply::Ignored;
        }
        let letter = |c: &str| key.is(c) && !m.ctrl && !m.alt;
        match page {
            _ if letter("r") => {
                self.again(page, ctx);
                return Reply::Command(Command::Retry);
            }
            Page::Detail(id) if letter("e") => self.turn(id, ctx),
            Page::Detail(id) => self.page_key(id, key, m, ctx),
            Page::List => {}
        }
        Reply::Handled
    }

    fn action(&mut self, page: &Page, index: u8, ctx: &Ctx) -> Reply {
        if ctx.repo.root.is_none() {
            return if index == ACT_NOTICE && ctx.repo.dir.is_some() { Reply::Command(Command::InitRepo) } else { Reply::Ignored };
        }
        match (page, index) {
            (Page::List, ACT_SHOW) => return ctx.selected.and_then(|row| self.open(page, row, ctx)).map_or(Reply::Handled, Reply::Push),
            (Page::Detail(_), ACT_BACK) => return Reply::Command(Command::Back),
            (Page::Detail(id), ACT_WORDS) => self.turn(id, ctx),
            (_, BANNER) => self.again(page, ctx),
            _ => return Reply::Ignored,
        }
        Reply::Handled
    }

    fn done(&mut self, done: Done, ctx: &Ctx) -> Reply {
        if done.tag != CHECK {
            return Reply::Handled;
        }
        let asked = std::mem::take(&mut self.asked);
        let answer = match done.take::<Answer>() {
            Ok(answer) => answer,
            Err(e) => asked.into_iter().map(|r| (r, Err(e.to_string()))).collect(),
        };
        let opened = find(&self.open.id, ctx).map(|(r, _)| &r.id);
        for (of, checked) in answer {
            // One diff is kept, of the finding opened last: it can be long.
            let (places, diff) = match checked {
                Ok(c) => (Ok(c.places), (opened == Some(&of.id)).then(|| Arc::new(c.diff))),
                Err(e) => (Err(e), None),
            };
            self.reads.insert(of.id.clone(), Read { of, places, diff, fresh: true });
        }
        for (id, r) in &mut self.reads {
            r.diff.take_if(|_| opened != Some(id));
        }
        self.reads.retain(|id, _| ctx.reviews.iter().any(|r| r.id == *id));
        self.mark(ctx);
        Reply::Handled
    }

    fn shown(&mut self, page: &Page, ctx: &Ctx) {
        self.again(page, ctx);
    }

    fn changed(&mut self, page: &Page, ctx: &Ctx) {
        self.again(page, ctx);
    }

    fn moved(&mut self, page: &Page, _row: Option<usize>, ctx: &Ctx) {
        self.look(page, ctx);
    }

    fn forget(&mut self) {
        *self = Findings::default();
    }

    fn first_row(&self, page: &Page, ctx: &Ctx) -> Option<usize> {
        (*page == Page::List).then(|| rows::first(ctx.reviews)).flatten()
    }

    fn row_id(&self, page: &Page, row: usize, ctx: &Ctx) -> Option<String> {
        (*page == Page::List).then(|| rows::id(ctx.reviews, row)).flatten()
    }

    fn row_of(&self, page: &Page, id: &str, ctx: &Ctx) -> Option<usize> {
        (*page == Page::List).then(|| rows::row(ctx.reviews, id)).flatten()
    }

    fn scroll(&mut self, page: &Page, points: f32, ctx: &Ctx) -> bool {
        if let Page::Detail(id) = page {
            self.scroll_page(id, points, ctx);
        }
        true
    }

    fn shortcuts(&self) -> Vec<(Vec<String>, String)> {
        let k = |key: &str, what: &str| (vec![key.to_string()], what.to_string());
        vec![k("↩", "Show the finding, its lines marked in the diff"), k("e", "Its whole text, or the diff again"), k("r", "Read the diff again")]
    }
}
