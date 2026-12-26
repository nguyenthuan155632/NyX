//! The Review section: what agents found in this repository and published
//! with `nyx review` (`nyx_review`), and one of it opened over the lines
//! it is about. Nothing here is GitHub's: a pull request's review, its
//! comments and what was viewed of it are `review`'s.
//!
//! The reviews come with `Ctx::reviews`, as they are now, and only the app
//! changes them: what the person asks for goes to it as an [`Ask`]. Where a
//! finding is comes from the diff as it is now (`reading`). Until that is
//! answered, and wherever those lines are not what they were, nothing is
//! marked. Only the reviews in view are read, and only while they are.

mod page;
mod places;
mod reading;
mod rows;
#[cfg(test)]
mod steps_tests;
#[cfg(test)]
pub(crate) mod tests;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use nyx_review::{FindingId, Item, Location, Place, Resolution, Review, ReviewId};

use super::dialog::Confirm;
use super::diffpane::DiffPane;
use super::list::Page;
use super::screen::{Command, Ctx, Reply, Screen, Seen};
use super::worker::Done;
use super::{BANNER, Dialog, Key, Mods};
use crate::ui::git::{ScreenView, Span};
pub use places::{Ask, At, Edit, InEditor};
use reading::{Ends, Read};

/// The notice's button (`git init`), a finding's Show, and on its page the
/// way back, the whole of its words, both sides of the diff, the editor, the
/// lines offered for those that moved, and dismissing the review.
pub const ACT_NOTICE: u8 = 0;
pub const ACT_SHOW: u8 = 1;
pub const ACT_BACK: u8 = 2;
pub const ACT_WORDS: u8 = 3;
pub const ACT_SPLIT: u8 = 4;
pub const ACT_EDIT: u8 = 5;
pub const ACT_USE: u8 = 6;
/// And from here on, each of its places.
pub const ACT_PLACE: u8 = 32;

const DISMISS: &str = "review_dismiss";

/// The finding opened last.
#[derive(Default)]
struct Open {
    /// Its page (`id_of`).
    id: String,
    /// The location shown, once another than the one that stands for the
    /// finding was asked for.
    at: Option<usize>,
    pane: DiffPane,
    /// What `pane` has marked: another place is revealed, the same one
    /// stays where it was scrolled to.
    target: Option<(usize, Location)>,
    /// The words take the whole page, and the keys that scroll.
    words: bool,
    /// The words, scrolled this far, in points.
    top: f32,
    /// Where to have the marked lines once they are read (`Screen::see`).
    down: Option<f32>,
}

#[derive(Default)]
pub struct Findings {
    reads: HashMap<ReviewId, Read>,
    /// Counts the answers, for the rows kept.
    answers: u64,
    /// The commits pull requests compared when they were last looked up.
    ends: HashMap<u64, Ends>,
    /// The reviews of the job that is out.
    asked: Vec<Arc<Review>>,
    open: Open,
    /// Diffs show both sides beside each other.
    split: bool,
    rows: RefCell<Option<rows::Kept>>,
    chosen: rows::Chosen,
    /// The review the dialog asks about.
    dismissing: Option<ReviewId>,
}

/// The id of a finding, of its row and its page.
fn id_of(review: &Review, item: &Item) -> String {
    format!("{}/{}", review.id, item.id())
}

/// The finding `id` is of, where it is now.
fn find<'a>(id: &str, ctx: &Ctx<'a>) -> Option<(&'a Arc<Review>, usize)> {
    let (review, finding) = id.split_once('/')?;
    let (review, finding) = (ReviewId::parse(review).ok()?, FindingId::parse(finding)?);
    let review = ctx.reviews.iter().find(|r| r.id == review)?;
    Some((review, review.items.iter().position(|i| i.is(&finding))?))
}

impl Findings {
    /// Show the page of finding `i` of `review`, from its start.
    fn show(&mut self, review: &Review, i: usize, ctx: &Ctx) -> Page {
        let id = id_of(review, &review.items[i]);
        let page = Page::Detail(id.clone());
        self.open = Open { id, ..Open::default() };
        self.open.pane.split = self.split;
        // What is known shows at once; it is read again meanwhile.
        self.mark(ctx);
        self.again(&page, ctx);
        page
    }

    /// Mark the lines of the location shown in their diff, as last read.
    fn mark(&mut self, ctx: &Ctx) {
        let Some((review, i)) = find(&self.open.id, ctx) else {
            return;
        };
        let Some(k) = self.showing(&review.items[i]) else {
            return;
        };
        let Some(Resolution::Resolved(Place::Diff(place))) = self.place(review, i, k).cloned() else {
            return;
        };
        let Some(diff) = self.reads.get(&review.id).and_then(|r| r.diff.clone()) else {
            return;
        };
        let target = review.items[i].location(k).map(|l| (k, l.clone()));
        let room = self.split(review, i, ctx).diff;
        let reveal = self.open.target != target;
        self.open.target = target;
        self.open.pane.show_marked(diff, place, reveal, (ctx.width, room, ctx.mono));
        if let Some(down) = self.open.down.take() {
            self.open.pane.put_down(down, (ctx.width, room, ctx.mono));
        }
    }

    /// Ask before the review of row `row`, or of the page shown, goes; the
    /// newest one when neither says which.
    fn ask_dismiss(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) -> Reply {
        let review = match page {
            Page::Detail(id) => find(id, ctx).map(|(r, _)| r),
            Page::List => row.and_then(|row| self.review_of(row, ctx)).or(ctx.reviews.first()),
        };
        review.map_or(Reply::Handled, |r| self.dismiss(r))
    }

    fn dismiss(&mut self, review: &Review) -> Reply {
        self.dismissing = Some(review.id.clone());
        let n = review.items.len();
        let lost = match n {
            0 => "It has no findings.".to_string(),
            1 => "Its finding goes with it, and the lines kept of it.".to_string(),
            n => format!("Its {n} findings go with it, and the lines kept of them."),
        };
        let title = vec![Span::plain("Dismiss "), Span::plain(&format!("“{}”", review.title)), Span::plain("?")];
        let text = vec![Span::plain(&lost), Span::plain(" No file and nothing on GitHub changes.")];
        Reply::Confirm(Dialog::new(DISMISS, title, text, "Dismiss", Confirm::CmdBackspace))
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
        let (review, i) = self.finding(row, ctx).filter(|_| *page == Page::List)?;
        Some(self.show(review, i, ctx))
    }

    fn enter(&mut self, page: &Page, _row: Option<usize>, ctx: &Ctx) -> Reply {
        match page {
            Page::Detail(id) => self.edit(id, ctx),
            Page::List => Reply::Ignored,
        }
    }

    fn key(&mut self, page: &Page, row: Option<usize>, key: &Key, m: Mods, ctx: &Ctx) -> Reply {
        if ctx.repo.root.is_none() {
            return match key {
                Key::Enter if m.cmd && !m.shift && !m.alt && !m.ctrl && ctx.repo.dir.is_some() => Reply::Command(Command::InitRepo),
                _ => Reply::Ignored,
            };
        }
        if m.cmd {
            return Reply::Ignored;
        }
        let letter = match key {
            Key::Char(c) if !m.ctrl && !m.alt => c.as_str(),
            _ => "",
        };
        match (page, letter) {
            (_, "r") => {
                self.forget_ends();
                self.again(page, ctx);
                return Reply::Command(Command::Retry);
            }
            (_, "x") => return self.ask_dismiss(page, row, ctx),
            (_, "n") => return self.next(page, row, 1, ctx),
            (_, "p") => return self.next(page, row, -1, ctx),
            (Page::Detail(id), "]") => self.next_place(id, 1, ctx),
            (Page::Detail(id), "[") => self.next_place(id, -1, ctx),
            (Page::Detail(_), "d") => self.turn_split(),
            (Page::Detail(id), "o") => return self.edit(id, ctx),
            (Page::Detail(id), "u") => return self.take_offer(id, ctx),
            (Page::Detail(id), "e") => self.turn(id, ctx),
            (Page::Detail(id), _) => self.page_key(id, key, m, ctx),
            (Page::List, _) => {}
        }
        Reply::Handled
    }

    fn action(&mut self, page: &Page, index: u8, ctx: &Ctx) -> Reply {
        if ctx.repo.root.is_none() {
            return if index == ACT_NOTICE && ctx.repo.dir.is_some() { Reply::Command(Command::InitRepo) } else { Reply::Ignored };
        }
        match (page, index) {
            (Page::List, ACT_SHOW) => return ctx.selected.and_then(|row| self.open(page, row, ctx)).map_or(Reply::Handled, Reply::Push),
            (_, BANNER) => {
                self.forget_ends();
                self.again(page, ctx);
            }
            (Page::Detail(_), ACT_BACK) => return Reply::Command(Command::Back),
            (Page::Detail(id), ACT_WORDS) => self.turn(id, ctx),
            (Page::Detail(_), ACT_SPLIT) => self.turn_split(),
            (Page::Detail(id), ACT_EDIT) => return self.edit(id, ctx),
            (Page::Detail(id), ACT_USE) => return self.take_offer(id, ctx),
            (Page::Detail(id), k @ ACT_PLACE..) => self.go_to_place(id, usize::from(k - ACT_PLACE), ctx),
            _ => return Reply::Ignored,
        }
        Reply::Handled
    }

    /// The button of a review's title.
    fn item(&mut self, _page: &Page, code: u32, ctx: &Ctx) -> Reply {
        match ctx.reviews.iter().find(|r| rows::code(&r.id) == code) {
            Some(review) => self.dismiss(review),
            None => Reply::Ignored,
        }
    }

    fn confirmed(&mut self, tag: &str, _check: bool, _radio: usize, _text: &str, _ctx: &Ctx) -> Reply {
        match self.dismissing.take().filter(|_| tag == DISMISS) {
            Some(review) => Reply::Command(Command::Review(Ask::Dismiss(review))),
            None => Reply::Handled,
        }
    }

    fn done(&mut self, done: Done, ctx: &Ctx) -> Reply {
        self.take_answer(done, ctx);
        self.mark(ctx);
        Reply::Handled
    }

    fn shown(&mut self, page: &Page, ctx: &Ctx) {
        self.again(page, ctx);
    }

    fn changed(&mut self, page: &Page, ctx: &Ctx) {
        self.again(page, ctx);
    }

    fn back(&mut self, page: &Page, ctx: &Ctx) {
        self.again(page, ctx);
    }

    fn due(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        self.pull_due(now, ctx)
    }

    fn moved(&mut self, page: &Page, row: Option<usize>, ctx: &Ctx) {
        if *page == Page::List {
            self.choose(row, ctx);
        }
        // One dismissed leaves nothing of it here.
        if !self.open.id.is_empty() && find(&self.open.id, ctx).is_none() {
            self.open = Open::default();
        }
        self.reads.retain(|id, _| ctx.reviews.iter().any(|r| r.id == *id));
        self.look(page, ctx);
    }

    fn refiltered(&mut self, ctx: &Ctx) -> Option<usize> {
        self.chosen_row(ctx)
    }

    fn forget(&mut self) {
        *self = Findings { split: self.split, ..Findings::default() };
    }

    fn first_row(&self, page: &Page, ctx: &Ctx) -> Option<usize> {
        (*page == Page::List).then(|| self.first(ctx)).flatten()
    }

    fn row_id(&self, page: &Page, row: usize, ctx: &Ctx) -> Option<String> {
        (*page == Page::List).then(|| self.id(row, ctx)).flatten()
    }

    fn row_of(&self, page: &Page, id: &str, ctx: &Ctx) -> Option<usize> {
        (*page == Page::List).then(|| self.row(id, ctx)).flatten()
    }

    fn scroll(&mut self, page: &Page, points: f32, ctx: &Ctx) -> bool {
        if let Page::Detail(id) = page {
            self.scroll_page(id, points, ctx);
        }
        true
    }

    /// Both sides of a diff want the whole window.
    fn full(&self, page: &Page) -> bool {
        self.split && *page != Page::List
    }

    fn seen(&self, page: &Page, ctx: &Ctx) -> Option<Seen> {
        (*page != Page::List).then(|| Seen { at: self.open.at, words: self.open.words, top: self.open.top, down: self.open.pane.down(ctx.width, ctx.mono) })
    }

    fn see(&mut self, page: &Page, seen: &Seen, ctx: &Ctx) {
        let Page::Detail(id) = page else {
            return;
        };
        let Some((review, i)) = find(id, ctx) else {
            return;
        };
        self.show(review, i, ctx);
        self.open = Open { at: seen.at, words: seen.words, top: seen.top, down: seen.down, target: None, ..std::mem::take(&mut self.open) };
        self.mark(ctx);
    }

    fn lost(&self, at: &At, ctx: &Ctx) -> bool {
        self.is_lost(at, ctx)
    }

    fn shortcuts(&self) -> Vec<(Vec<String>, String)> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|k| k.to_string()).collect(), what.to_string());
        vec![
            k(&["↩"], "Show the finding, its lines marked in the diff"),
            k(&["n", "p"], "Next / previous finding, also over a finding"),
            k(&["/"], "Filter: words, agent:name file:src/ cat:perf sev:high"),
            k(&["/"], "…and is:open is:here is:stale is:unavailable"),
            k(&["x"], "Dismiss the review"),
            k(&["r"], "Read the diff again"),
        ]
    }

    fn more_shortcuts(&self) -> Vec<(String, super::screen::Shortcuts)> {
        let k = |keys: &[&str], what: &str| (keys.iter().map(|k| k.to_string()).collect(), what.to_string());
        let rows = vec![
            k(&["]", "["], "Next / previous place it is about"),
            k(&["o"], "Open the place in the editor  (or ↩)"),
            k(&["⌘["], "Back here from the editor"),
            k(&["d"], "Unified / split"),
            k(&["e"], "Its whole text, or the diff again"),
            k(&["u"], "Use the lines offered for those that moved"),
        ];
        vec![(PAGE_KEYS.into(), rows)]
    }

    fn sheet_first(&self, page: &Page) -> Option<String> {
        (*page != Page::List).then(|| PAGE_KEYS.into())
    }
}

/// The title of the page's keys in the shortcuts sheet.
const PAGE_KEYS: &str = "A finding";
