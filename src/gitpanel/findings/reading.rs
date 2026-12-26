//! Reading where the findings are: a job ties each of them to its lines
//! again, in the diff and the files as they are by then
//! (`nyx_review::source::check`). It only reads. For a pull request it also
//! asks GitHub which commits that compares now, at most once in
//! [`PULL_FOR`]; what cannot be looked up is taken as it was.

use std::time::Duration;

use nyx_git::Diff;
use nyx_git::github::PrEnds;
use nyx_review::Comparison;
use nyx_review::source::{self, Checked, Offer};

use super::super::soonest;
use super::super::worker::{DIFF, Job};
use super::*;

const CHECK: &str = "review_check";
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

/// A review looked up: the commits of its pull request, when GitHub was
/// asked for them, and where its findings are.
struct Looked {
    of: Arc<Review>,
    ends: Option<PrEnds>,
    checked: Result<Checked, String>,
}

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
        let now = Instant::now();
        let gh = ctx.github.handle().cloned();
        let ask: Vec<_> = ask
            .into_iter()
            .map(|r| {
                let known = pull_of(&r).and_then(|n| self.ends.get(&n));
                let old = known.is_none_or(|e| now.saturating_duration_since(e.at) >= PULL_FOR);
                (known.and_then(|e| e.ends.clone()), old, r)
            })
            .collect();
        let read = move |repo: &nyx_git::Repo| -> Result<Vec<Looked>, nyx_git::Error> {
            let look = |(known, old, of): (Option<PrEnds>, bool, Arc<Review>)| {
                let number = pull_of(&of).filter(|_| old).and_then(|n| u32::try_from(n).ok());
                let ends = gh.as_ref().zip(number).and_then(|(gh, n)| gh.pull_request_ends(n).ok());
                let checked = source::check(repo, &of.comparison, &of.snapshot, ends.as_ref().or(known.as_ref()), &of.items);
                Looked { of, ends, checked }
            };
            Ok(ask.into_iter().map(look).collect())
        };
        ctx.run(Job::on_repo(DIFF, CHECK, read).coalesced());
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

    /// A pull request can get commits while its review shows: those read
    /// since the last change are read again when their time has come.
    pub(super) fn pull_due(&mut self, now: Instant, ctx: &Ctx) -> (bool, Option<Instant>) {
        if !ctx.here || ctx.github.handle().is_none() {
            return (false, None);
        }
        let read: Vec<Arc<Review>> = self.reads.values().filter(|r| r.fresh && pull_of(&r.of).is_some()).map(|r| Arc::clone(&r.of)).collect();
        let due = read.iter().filter_map(|r| self.ends.get(&pull_of(r)?)).map(|e| e.at + PULL_FOR).min();
        if due.is_some_and(|at| at <= now) && self.asked.is_empty() {
            self.read(read, ctx);
            return (true, None);
        }
        (false, soonest(now, [due]))
    }

    pub(super) fn take_answer(&mut self, done: Done, ctx: &Ctx) {
        if done.tag != CHECK {
            return;
        }
        let asked = std::mem::take(&mut self.asked);
        let answer = match done.take::<Vec<Looked>>() {
            Ok(answer) => answer,
            Err(e) => asked.into_iter().map(|of| Looked { of, ends: None, checked: Err(e.to_string()) }).collect(),
        };
        let now = Instant::now();
        let opened = find(&self.open.id, ctx).map(|(r, _)| &r.id);
        for Looked { of, ends, checked } in answer {
            if let Some(number) = pull_of(&of) {
                let known = self.ends.entry(number).or_insert(Ends { at: now, ends: None });
                // Not looked up is not asked again at once either.
                if ends.is_some() || now.saturating_duration_since(known.at) >= PULL_FOR {
                    known.at = now;
                }
                known.ends = ends.or(known.ends.take());
            }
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

    /// It is known that the lines of location `at` are not there any more.
    pub(super) fn is_lost(&self, at: &At, ctx: &Ctx) -> bool {
        let Some(review) = ctx.reviews.iter().find(|r| r.id == at.review) else {
            return false;
        };
        let i = review.items.iter().position(|i| i.is(&at.finding));
        let place = i.and_then(|i| self.place(review, i, at.location));
        matches!(place, Some(Resolution::Stale | Resolution::Unavailable(_)))
    }
}
