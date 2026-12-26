//! The reviews NyX has, in memory only. A finding is added by whoever started
//! its review, once for each id, and only forwards: the same message again
//! changes nothing, and one from before the last is refused.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::anchor::Binding;
use crate::finding::{Finding, Location};
use crate::limits::{self, MAX_FINDINGS, MAX_PATH, MAX_REVIEWS, MAX_TITLE};
use crate::origin::Origin;
use crate::review::{self, Comparison, Item, Pane, Publisher, Review, ReviewId, Snapshot, State};

/// All reviews, oldest first, as they are at one moment. Cheap to clone.
pub type Reviews = Arc<[Arc<Review>]>;

/// A review to start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewReview {
    /// The top folder of the repository, with no link in it.
    pub root: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    #[serde(default)]
    pub origin: Origin,
}

impl NewReview {
    /// Whether every part is within its bounds.
    pub fn check(&self) -> Result<(), String> {
        limits::line("root", &self.root, MAX_PATH)?;
        if !self.root.starts_with('/') {
            return Err("root is not an absolute path".into());
        }
        limits::line("title", &self.title, MAX_TITLE)?;
        review::check_agent(self.agent.as_deref())?;
        self.comparison.check(&self.snapshot)
    }
}

/// What came of a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Published {
    Added,
    /// It took the place of the one with its id.
    Updated,
    /// The same as the one there.
    Unchanged,
}

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoReview(ReviewId),
    /// Another pane started it.
    NotYours(ReviewId),
    Finished(ReviewId),
    /// An older sequence than the one there, or the same with other content.
    OutOfOrder { finding: String, have: u64, got: u64 },
    /// It has [`MAX_FINDINGS`].
    Full(ReviewId),
    /// Something in it is out of bounds.
    Invalid(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NoReview(id) => write!(f, "there is no review {id}; NyX keeps the last {MAX_REVIEWS} until it quits"),
            Refusal::NotYours(id) => write!(f, "{id} was started in another pane; only that one can add to it, finish it or dismiss it"),
            Refusal::Finished(id) => write!(f, "{id} is finished; start another review to add to"),
            Refusal::OutOfOrder { finding, have, got } if have == got => {
                write!(f, "{finding} has other content with sequence {got} already; send a change with a higher one")
            }
            Refusal::OutOfOrder { finding, have, got } => write!(f, "{finding} is at sequence {have} already; {got} is out of order"),
            Refusal::Full(id) => write!(f, "{id} has {MAX_FINDINGS} findings, which is the most there can be"),
            Refusal::Invalid(why) => f.write_str(why),
        }
    }
}

/// See the module.
#[derive(Debug, Default)]
pub struct Store {
    reviews: Vec<Arc<Review>>,
    /// How many were started.
    started: u64,
}

impl Store {
    /// Start a review that `pane` can add to. The oldest finished one goes
    /// when there are too many, or else the oldest: an agent that is gone
    /// never finishes its own.
    pub fn start(&mut self, pane: Pane, new: NewReview) -> Result<ReviewId, Refusal> {
        new.check().map_err(Refusal::Invalid)?;
        if self.reviews.len() >= MAX_REVIEWS {
            let old = self.reviews.iter().position(|r| r.state == State::Finished).unwrap_or(0);
            self.reviews.remove(old);
        }
        self.started += 1;
        let id = ReviewId::new(self.started);
        self.reviews.push(Arc::new(Review {
            id: id.clone(),
            root: new.root,
            title: new.title,
            comparison: new.comparison,
            snapshot: new.snapshot,
            origin: new.origin,
            publishers: vec![Publisher { pane, agent: new.agent }],
            state: State::Open,
            items: Vec::new(),
        }));
        Ok(id)
    }

    /// Add `finding`, whose locations are bound as `bindings` says, to review
    /// `id`, or put it in the place of the one with its id.
    pub fn publish(&mut self, pane: Pane, id: &ReviewId, finding: Finding, bindings: Vec<Binding>) -> Result<Published, Refusal> {
        let (review, by) = self.open(pane, id)?;
        let item = Item::new(finding, bindings, by);
        item.check().map_err(Refusal::Invalid)?;
        // Two publishers may give two findings the same id.
        let Some(at) = review.items.iter().position(|i| i.by == by && i.finding.id == item.finding.id) else {
            if review.items.len() >= MAX_FINDINGS {
                return Err(Refusal::Full(id.clone()));
            }
            Arc::make_mut(review).items.push(Arc::new(item));
            return Ok(Published::Added);
        };
        let (have, got) = (review.items[at].finding.sequence, item.finding.sequence);
        // Said twice, it is bound as it was the first time.
        if have == got && review.items[at].finding == item.finding {
            return Ok(Published::Unchanged);
        }
        if got <= have {
            return Err(Refusal::OutOfOrder { finding: item.finding.id, have, got });
        }
        Arc::make_mut(review).items[at] = Arc::new(item);
        Ok(Published::Updated)
    }

    /// Close review `id` to more findings; how many it has.
    pub fn finish(&mut self, pane: Pane, id: &ReviewId) -> Result<usize, Refusal> {
        let (review, _) = self.open(pane, id)?;
        Arc::make_mut(review).state = State::Finished;
        Ok(review.items.len())
    }

    /// Forget review `id`, which `pane` started, finished or not: its
    /// findings, and the text of the code they are tied to.
    pub fn dismiss(&mut self, pane: Pane, id: &ReviewId) -> Result<(), Refusal> {
        self.get(id)?.publisher(pane).ok_or_else(|| Refusal::NotYours(id.clone()))?;
        self.forget(id);
        Ok(())
    }

    /// Forget review `id`, as the person said; whether it was there.
    pub fn forget(&mut self, id: &ReviewId) -> bool {
        let before = self.reviews.len();
        self.reviews.retain(|r| r.id != *id);
        self.reviews.len() < before
    }

    /// Location `i` of `finding` is at `to` now, as the person said. A review
    /// that is finished is still theirs to read, so this goes there too.
    pub fn rebind(&mut self, id: &ReviewId, finding: &str, i: usize, to: Location) -> Result<(), Refusal> {
        let review = self.reviews.iter_mut().find(|r| r.id == *id).ok_or_else(|| Refusal::NoReview(id.clone()))?;
        let at = review.items.iter().position(|item| item.finding.id == finding).ok_or_else(|| Refusal::Invalid(format!("{id} has no finding {finding}")))?;
        let mut item = Item::clone(&review.items[at]);
        item.rebind(i, to).map_err(Refusal::Invalid)?;
        Arc::make_mut(review).items[at] = Arc::new(item);
        Ok(())
    }

    pub fn get(&self, id: &ReviewId) -> Result<&Arc<Review>, Refusal> {
        self.reviews.iter().find(|r| r.id == *id).ok_or_else(|| Refusal::NoReview(id.clone()))
    }

    pub fn is_empty(&self) -> bool {
        self.reviews.is_empty()
    }

    /// All of them.
    pub fn reviews(&self) -> Reviews {
        self.reviews.iter().cloned().collect()
    }

    /// Review `id`, to which `pane` may add, and which publisher it is.
    fn open(&mut self, pane: Pane, id: &ReviewId) -> Result<(&mut Arc<Review>, usize), Refusal> {
        let review = self.reviews.iter_mut().find(|r| r.id == *id).ok_or_else(|| Refusal::NoReview(id.clone()))?;
        let by = review.publisher(pane).ok_or_else(|| Refusal::NotYours(id.clone()))?;
        if review.state == State::Finished {
            return Err(Refusal::Finished(id.clone()));
        }
        Ok((review, by))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::anchor::Anchor;
    use crate::finding::Side;
    use crate::finding::tests::CHECKOUT;

    pub(crate) const ME: Pane = Pane { pid: 7, pane: 1 };
    const OTHER: Pane = Pane { pid: 7, pane: 2 };

    pub(crate) fn new() -> NewReview {
        NewReview {
            root: "/work/shop".into(),
            title: "Checkout review".into(),
            agent: Some("reviewer".into()),
            comparison: Comparison::Working,
            snapshot: Snapshot::default(),
            origin: Origin::Agent,
        }
    }

    /// The finding of the documentation as `id` at `sequence`, with no place.
    pub(crate) fn finding(id: &str, sequence: u64, title: &str) -> (Finding, Vec<Binding>) {
        let f = Finding { id: id.into(), sequence, title: title.into(), ..Finding::parse(CHECKOUT.as_bytes()).unwrap() };
        let bindings = f.locations.iter().map(|_| Binding::Unavailable { reason: "no such file".into() }).collect();
        (f, bindings)
    }

    fn add(s: &mut Store, pane: Pane, id: &ReviewId, (f, b): (Finding, Vec<Binding>)) -> Result<Published, Refusal> {
        s.publish(pane, id, f, b)
    }

    #[test]
    fn a_finding_is_there_once_and_only_goes_forwards() {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        assert_eq!(id.to_string(), "r_1");
        assert_eq!(add(&mut s, ME, &id, finding("a", 2, "First")), Ok(Published::Added));
        assert_eq!(add(&mut s, ME, &id, finding("b", 1, "Second")), Ok(Published::Added));
        assert_eq!(add(&mut s, ME, &id, finding("a", 2, "First")), Ok(Published::Unchanged));
        let shown = s.reviews();
        assert_eq!(add(&mut s, ME, &id, finding("a", 3, "Better")), Ok(Published::Updated));
        for (got, title) in [(2, "First"), (1, "Older"), (3, "Other words")] {
            assert_eq!(add(&mut s, ME, &id, finding("a", got, title)), Err(Refusal::OutOfOrder { finding: "a".into(), have: 3, got }), "{title}");
        }
        let titles = |r: &Review| r.items.iter().map(|i| i.finding.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(s.get(&id).unwrap()), ["Better", "Second"], "in the order they first came");
        assert_eq!(titles(&shown[0]), ["First", "Second"], "who holds the reviews keeps what it has");
    }

    #[test]
    fn only_who_started_a_review_adds_to_it_and_only_until_it_is_finished() {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        for pane in [OTHER, Pane { pid: 8, ..ME }] {
            assert_eq!(add(&mut s, pane, &id, finding("a", 1, "A")), Err(Refusal::NotYours(id.clone())));
            assert_eq!(s.finish(pane, &id), Err(Refusal::NotYours(id.clone())));
        }
        add(&mut s, ME, &id, finding("a", 1, "A")).unwrap();
        assert_eq!(s.finish(ME, &id), Ok(1));
        assert_eq!(add(&mut s, ME, &id, finding("a", 2, "A")), Err(Refusal::Finished(id.clone())));
        assert_eq!(s.finish(ME, &id), Err(Refusal::Finished(id.clone())));
        assert_eq!(s.get(&id).unwrap().items.len(), 1, "it can still be read");
        let none = ReviewId::parse("r_9").unwrap();
        assert_eq!(add(&mut s, ME, &none, finding("a", 1, "A")), Err(Refusal::NoReview(none)));
    }

    #[test]
    fn what_comes_in_is_checked_again() {
        let mut s = Store::default();
        let mut start = |change: &dyn Fn(&mut NewReview)| {
            let mut n = new();
            change(&mut n);
            s.start(ME, n).unwrap_err().to_string()
        };
        assert!(start(&|n| n.root = "work".into()).contains("absolute"));
        assert!(start(&|n| n.title = "\u{1b}]0;x".into()).contains("control character"));
        assert!(start(&|n| n.agent = Some("a\nb".into())).contains("one line"));
        assert!(start(&|n| n.comparison = Comparison::Branch { base: "main".into() }).contains("needs its base"));
        assert!(start(&|n| n.snapshot.head = Some("--output=x".into())).contains("not a commit"));
        let id = s.start(ME, new()).unwrap();
        let (mut f, b) = finding("a", 1, "A");
        assert!(add(&mut s, ME, &id, (f.clone(), Vec::new())).unwrap_err().to_string().contains("binding"));
        f.locations[0] = crate::Location::File { path: "../x".into(), start: 1, end: 1 };
        assert!(add(&mut s, ME, &id, (f, b)).unwrap_err().to_string().contains(".."));
        assert!(s.get(&id).unwrap().items.is_empty());
    }

    /// A finding with one location of a diff and one of a file, both bound.
    fn placed() -> (Finding, Vec<Binding>) {
        let mut f = finding("a", 1, "A").0;
        f.locations = vec![crate::Location::Diff { path: "a.rs".into(), side: Side::New, start: 3, end: 4 }, crate::Location::File { path: "b.rs".into(), start: 1, end: 1 }];
        let paths = (Some("a.rs".into()), Some("a.rs".into()));
        (f, vec![Binding::Bound(Anchor::new(paths, &["one", "two"])), Binding::Unavailable { reason: "no such file".into() }])
    }

    #[test]
    fn a_new_place_is_the_persons_and_the_agents_stays() {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        let (f, b) = placed();
        s.publish(ME, &id, f.clone(), b.clone()).unwrap();
        s.finish(ME, &id).unwrap();
        let at = |start, end| crate::Location::Diff { path: "a.rs".into(), side: Side::New, start, end };
        s.rebind(&id, "a", 0, at(7, 8)).unwrap();
        s.rebind(&id, "a", 0, at(9, 10)).unwrap();
        let item = Arc::clone(&s.get(&id).unwrap().items[0]);
        assert_eq!((item.location(0), &item.finding, &item.bindings, item.moved.len()), (Some(&at(9, 10)), &f, &b, 1));
        assert_eq!(item.primary().unwrap().0, &at(9, 10));
        assert_eq!(s.get(&id).unwrap().target(&item, 0).unwrap().start, 9);
        // The same lines in the file, where the diff does not show them.
        s.rebind(&id, "a", 0, crate::Location::File { path: "a.rs".into(), start: 9, end: 10 }).unwrap();
        for (i, to, why) in [
            (0, at(7, 9), "not one of the same lines"),
            (0, crate::Location::Diff { path: "a.rs".into(), side: Side::Old, start: 3, end: 4 }, "not one of the same lines"),
            (0, crate::Location::File { path: "../a.rs".into(), start: 3, end: 4 }, ".."),
            (1, crate::Location::File { path: "b.rs".into(), start: 2, end: 2 }, "never had lines"),
            (2, at(1, 2), "no such location"),
        ] {
            let err = s.rebind(&id, "a", i, to).unwrap_err().to_string();
            assert!(err.contains(why), "{err}");
        }
        assert!(s.rebind(&id, "b", 0, at(7, 8)).is_err());
        // Its own place takes it back.
        s.rebind(&id, "a", 0, at(3, 4)).unwrap();
        assert!(s.get(&id).unwrap().items[0].moved.is_empty());
    }

    #[test]
    fn a_dismissed_review_is_gone_with_all_it_held() {
        let mut s = Store::default();
        let (a, b) = (s.start(ME, new()).unwrap(), s.start(OTHER, new()).unwrap());
        s.finish(ME, &a).unwrap();
        assert_eq!(s.dismiss(OTHER, &a), Err(Refusal::NotYours(a.clone())));
        let held = Arc::downgrade(s.get(&a).unwrap());
        assert_eq!(s.dismiss(ME, &a), Ok(()), "also one that is finished");
        assert!(held.upgrade().is_none());
        assert_eq!(s.dismiss(ME, &a), Err(Refusal::NoReview(a.clone())));
        assert!(s.forget(&b) && !s.forget(&b), "the person may dismiss any");
        assert!(s.is_empty());
        assert_eq!(s.start(ME, new()).unwrap().to_string(), "r_3", "an id is never used again");
    }

    #[test]
    fn there_are_only_so_many() {
        let mut s = Store::default();
        let first = s.start(ME, new()).unwrap();
        let second = s.start(ME, new()).unwrap();
        s.finish(ME, &second).unwrap();
        for _ in 2..MAX_REVIEWS {
            s.start(ME, new()).unwrap();
        }
        s.start(ME, new()).unwrap();
        assert!(s.get(&first).is_ok(), "one that is open stays");
        assert_eq!(s.get(&second), Err(Refusal::NoReview(second)));
        let last = s.start(ME, new()).unwrap();
        assert_eq!(s.get(&first), Err(Refusal::NoReview(first)), "unless all are");
        assert_eq!((s.reviews().len(), last.to_string()), (MAX_REVIEWS, "r_22".into()), "an id is never used again");
        for i in 0..MAX_FINDINGS {
            add(&mut s, ME, &last, finding(&format!("f{i}"), 1, "F")).unwrap();
        }
        assert_eq!(add(&mut s, ME, &last, finding("more", 1, "F")), Err(Refusal::Full(last.clone())));
        assert_eq!(add(&mut s, ME, &last, finding("f0", 2, "G")), Ok(Published::Updated), "those there can still change");
    }
}
