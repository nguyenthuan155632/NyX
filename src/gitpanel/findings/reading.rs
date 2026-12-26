//! Reading where the findings are: a job ties each of them to its lines
//! again, in the diff and the files as they are by then
//! (`nyx_review::source::check`). It only reads. For a pull request another
//! job, beside it, asks GitHub which commits that compares now, at most once
//! in [`PULL_FOR`]: the places are those of the commits known so far, which
//! can be read at once, and are read again when there are others.

use std::time::Duration;

use nyx_git::Diff;
use nyx_git::github::PrEnds;
use nyx_review::Comparison;
use nyx_review::source::{self, Checked, Offer};

use super::super::github::PULL_LANE;
use super::super::soonest;
use super::super::worker::{DIFF, Job};
use super::*;

const CHECK: &str = "review_check";
const ENDS: &str = "review_ends";
/// How long the commits of a pull request are taken as they were.
const PULL_FOR: Duration = Duration::from_secs(60);

/// Where the findings of a review were when its diff was last read.
pub(super) struct Read {
    pub of: Arc<Review>,
    pub places: Result<Vec<Vec<Resolution>>, String>,
    pub offers: Vec<Offer>,
    /// Of the review whose finding is open.
    pub diff: Option<Arc<Diff>>,
    /// Nothing changed since, as far as the panel knows.
    fresh: bool,
}

/// What a pull request compared `at` some time.
pub(super) struct Ends {
    at: Instant,
    /// `None` when it was never looked up.
    ends: Option<PrEnds>,
}

/// The commits that pull requests compare; `None` where GitHub did not say.
type Answer = Vec<(u64, Option<PrEnds>)>;

/// Whether `a` and `b` are at the same place, whatever else was made of them
/// since: what was read of the one is as true of the other.
fn same_place(a: &Arc<Item>, b: &Arc<Item>) -> bool {
    Arc::ptr_eq(a, b) || (a.finding == b.finding && a.bindings == b.bindings && a.moved == b.moved)
}

/// The pull request `review` is of.
fn pull_of(review: &Review) -> Option<u64> {
    if let Comparison::PullRequest { number } = review.comparison { Some(number) } else { None }
}

impl Findings {
    /// Where the locations of finding `i` of `review` are. `None` when that
    /// is not known: not read yet, not since the finding changed, or it
    /// could not be read.
    pub(super) fn places(&self, review: &Review, i: usize) -> Option<&[Resolution]> {
        let read = self.current(review, i)?;
        read.places.as_ref().ok()?.get(i).map(Vec::as_slice)
    }

    /// Whether it is known where they are by now: the files did not change since.
    pub(super) fn is_read(&self, review: &Review, i: usize) -> bool {
        self.reads.get(&review.id).is_some_and(|r| r.fresh) && self.places(review, i).is_some()
    }

    /// What was read of `review`, if finding `i` was then what it is now.
    fn current(&self, review: &Review, i: usize) -> Option<&Read> {
        let read = self.reads.get(&review.id)?;
        read.of.items.get(i).zip(review.items.get(i)).is_some_and(|(a, b)| same_place(a, b)).then_some(read)
    }

    /// Where location `k` of finding `i` is.
    pub(super) fn place(&self, review: &Review, i: usize, k: usize) -> Option<&Resolution> {
        self.places(review, i)?.get(k)
    }

    /// Where the location that stands for finding `i` is.
    pub(super) fn primary(&self, review: &Review, i: usize) -> Option<&Resolution> {
        self.place(review, i, review.items.get(i)?.finding.primary()?)
    }

    /// The lines that location `k` of finding `i` may have moved to.
    pub(super) fn offer(&self, review: &Review, i: usize, k: usize) -> Option<&Offer> {
        self.current(review, i)?.offers.iter().find(|o| (o.item, o.location) == (i, k))
    }

    /// Why the diff of `review` could not be read.
    pub(super) fn error(&self, review: &Review) -> Option<&str> {
        self.reads.get(&review.id)?.places.as_ref().err().map(String::as_str)
    }

    /// The reviews that what shows is about.
    fn wanted<'a>(&self, page: &Page, ctx: &Ctx<'a>) -> Vec<&'a Arc<Review>> {
        match page {
            Page::Detail(id) => find(id, ctx).map(|(r, _)| r).into_iter().collect(),
            Page::List => self.in_view(ctx),
        }
    }

    /// A status or a check moves no line: a review of which only that changed
    /// is not read again for it.
    pub(super) fn carry(&mut self, ctx: &Ctx) {
        for review in ctx.reviews {
            if let Some(read) = self.reads.get_mut(&review.id)
                && !Arc::ptr_eq(&read.of, review)
                && read.of.items.len() == review.items.len()
                && read.of.items.iter().zip(&review.items).all(|(a, b)| same_place(a, b))
            {
                read.of = Arc::clone(review);
            }
        }
    }

    /// Read the diff of the reviews in view that were not read as they are
    /// now, unless that is under way.
    pub(super) fn look(&mut self, page: &Page, ctx: &Ctx) {
        if !ctx.here || ctx.repo.root.is_none() {
            return;
        }
        let known = |w: &Arc<Review>| self.reads.get(&w.id).is_some_and(|r| r.fresh && Arc::ptr_eq(&r.of, w) && (*page == Page::List || r.diff.is_some() || r.places.is_err()));
        let ask: Vec<Arc<Review>> = self.wanted(page, ctx).into_iter().filter(|w| !w.items.is_empty() && !known(w)).cloned().collect();
        self.read(ask, ctx);
    }

    /// Read where the findings of `ask` are, unless that is under way.
    fn read(&mut self, mut ask: Vec<Arc<Review>>, ctx: &Ctx) {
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
        self.ask_ends(ask.iter().filter_map(|r| pull_of(r)), Instant::now(), ctx);
        let ask: Vec<_> = ask.into_iter().map(|r| (pull_of(&r).and_then(|n| self.ends.get(&n)?.ends.clone()), r)).collect();
        let read = move |repo: &nyx_git::Repo| -> Result<Vec<Result<Checked, String>>, nyx_git::Error> {
            let look = |(ends, of): (Option<PrEnds>, Arc<Review>)| source::check(repo, &of.comparison, &of.snapshot, ends.as_ref(), &of.items);
            Ok(ask.into_iter().map(look).collect())
        };
        ctx.run(Job::on_repo(DIFF, CHECK, read).coalesced());
    }

    /// Ask GitHub which commits the pull requests `numbers` compare, those it
    /// was not asked about lately; whether there are any.
    fn ask_ends(&mut self, numbers: impl Iterator<Item = u64>, now: Instant, ctx: &Ctx) -> bool {
        let Some(gh) = ctx.github.handle().cloned() else {
            return false;
        };
        let known = |n: &u64| self.asking.contains(n) || self.ends.get(n).is_some_and(|e| now.saturating_duration_since(e.at) < PULL_FOR);
        let mut ask: Vec<u64> = numbers.filter(|n| !known(n)).collect();
        ask.sort_unstable();
        ask.dedup();
        if ask.is_empty() {
            return false;
        }
        self.asking.extend(&ask);
        let ends = move |_: &super::super::worker::At| Ok::<Answer, nyx_git::Error>(ask.into_iter().map(|n| (n, u32::try_from(n).ok().and_then(|n| gh.pull_request_ends(n).ok()))).collect());
        ctx.run(Job::new(PULL_LANE, ENDS, ends));
        true
    }

    /// GitHub answered: reviews of pull requests that compare other commits
    /// than were known are read again.
    fn take_ends(&mut self, done: Done, ctx: &Ctx) {
        let asking = std::mem::take(&mut self.asking);
        let answer = done.take::<Answer>().unwrap_or_else(|_| asking.iter().map(|n| (*n, None)).collect());
        self.asking = asking.into_iter().filter(|n| answer.iter().all(|(of, _)| of != n)).collect();
        let now = Instant::now();
        let mut others = Vec::new();
        for (number, ends) in answer {
            // Not looked up is not asked again at once either.
            let known = self.ends.entry(number).or_insert(Ends { at: now, ends: None });
            known.at = now;
            if ends.is_some() && ends != known.ends {
                let was = std::mem::replace(&mut known.ends, ends);
                others.push((number, was, known.ends.clone()));
            }
        }
        // Until it was asked, a review was read as it was when it began.
        let began = |r: &Review, now: &Option<PrEnds>| now.as_ref().is_some_and(|e| r.snapshot.head.as_ref() == Some(&e.head_sha) && r.snapshot.base.as_ref() == Some(&e.base_sha));
        let is_other = |r: &Arc<Review>| others.iter().any(|(n, was, now)| pull_of(r) == Some(*n) && (was.is_some() || !began(r, now)));
        // Also what is being read, as that is with the commits known before.
        let mut again = if self.asked.iter().any(is_other) { std::mem::take(&mut self.asked) } else { Vec::new() };
        for r in self.reads.values_mut().filter(|r| is_other(&r.of)) {
            if r.fresh && ctx.here && !again.iter().any(|a| Arc::ptr_eq(a, &r.of)) {
                again.push(Arc::clone(&r.of));
            }
            r.fresh = false;
        }
        self.read(again, ctx);
    }

    /// The files may have changed: what is in view is read again, the rest
    /// when it comes into view.
    pub(super) fn again(&mut self, page: &Page, ctx: &Ctx) {
        self.asked.clear();
        for r in self.reads.values_mut() {
            r.fresh = false;
        }
        self.look(page, ctx);
    }

    /// Ask GitHub again, whenever it was asked last.
    pub(super) fn forget_ends(&mut self) {
        let long_ago = Instant::now().checked_sub(PULL_FOR);
        self.ends.retain(|_, e| {
            e.at = long_ago.unwrap_or(e.at);
            long_ago.is_some() && e.ends.is_some()
        });
    }

    /// A pull request can get commits while its review shows: GitHub is asked
    /// again when its time has come.
    pub(super) fn pull_due(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        if !ctx.here || ctx.github.handle().is_none() {
            return (false, None);
        }
        let read: Vec<Arc<Review>> = self.reads.values().filter(|r| r.fresh && pull_of(&r.of).is_some()).map(|r| Arc::clone(&r.of)).collect();
        let asked = self.ask_ends(read.iter().filter_map(|r| pull_of(r)), now, ctx);
        let due = read.iter().filter_map(|r| self.ends.get(&pull_of(r)?)).map(|e| e.at + PULL_FOR);
        (asked, soonest(now, due.map(Some)))
    }

    pub(super) fn take_answer(&mut self, done: Done, ctx: &Ctx) {
        if done.tag == ENDS {
            return self.take_ends(done, ctx);
        }
        if done.tag != CHECK {
            return;
        }
        let asked = std::mem::take(&mut self.asked);
        let checked = done.take::<Vec<Result<Checked, String>>>().unwrap_or_else(|e| asked.iter().map(|_| Err(e.to_string())).collect());
        let opened = find(&self.open.id, ctx).map(|(r, _)| &r.id);
        for (of, checked) in asked.into_iter().zip(checked) {
            // One diff is kept, of the finding opened last: it can be long.
            let (places, offers, diff) = match checked {
                Ok(c) => (Ok(c.places), c.offers, (opened == Some(&of.id)).then(|| Arc::new(c.diff))),
                Err(e) => (Err(e), Vec::new(), None),
            };
            self.reads.insert(of.id.clone(), Read { of, places, offers, diff, fresh: true });
        }
        for (id, r) in &mut self.reads {
            r.diff.take_if(|_| opened != Some(id));
        }
        self.reads.retain(|id, _| ctx.reviews.iter().any(|r| r.id == *id));
        self.carry(ctx);
        self.answers += 1;
    }

    /// It is known that the lines of location `at` are not there any more:
    /// not only that they were not, before the files changed again.
    pub(super) fn is_lost(&self, at: &At, ctx: &Ctx) -> bool {
        let Some(review) = ctx.reviews.iter().find(|r| r.id == at.review) else {
            return false;
        };
        if !self.reads.get(&review.id).is_some_and(|r| r.fresh) {
            return false;
        }
        let i = review.items.iter().position(|i| i.is(&at.finding));
        let place = i.and_then(|i| self.place(review, i, at.location));
        matches!(place, Some(Resolution::Stale | Resolution::Unavailable(_)))
    }
}
