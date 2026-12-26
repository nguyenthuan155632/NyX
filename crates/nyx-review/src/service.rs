//! The one place reviews change: NyX gives it each message and shows what it
//! says has changed. It knows no window, so all of it runs in a test.

use std::sync::Arc;

use serde::Serialize;

use crate::finding::Location;
use crate::review::{Pane, ReviewId};
use crate::reviewer::{FindingId, Reviewer, Sender};
use crate::standing::{self, Status};
use crate::store::{Published, Refusal, Reviews, Store};
use crate::wire::{Added, Attempts, Dismissed, Finished, Joined, Kept, Page, Request, Said, Started, Tried};

/// Most bytes of findings in one answer; a client reads at most 1 MiB.
const PAGE: usize = 256 * 1024;

/// What a message did to the reviews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Started(ReviewId),
    /// A finding is new or says something else; `first` when it is the first
    /// one of its review.
    Published { review: ReviewId, finding: FindingId, first: bool },
    /// Another reviewer was let in.
    Joined(ReviewId),
    Finished(ReviewId),
    /// The person said where the lines of a finding are now.
    Moved { review: ReviewId, finding: FindingId },
    /// How some of its findings stand, whether they were checked, or which
    /// are shown together. What they say and where they are is as it was.
    Said(ReviewId),
    /// It is gone, with everything in it.
    Dismissed(ReviewId),
}

/// Whom a message is from, as far as NyX knows its panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caller {
    pub pane: Pane,
    /// NyX has this pane now. An agent whose pane is closed can go on with its
    /// review, as one in tmux does, but none begins there.
    pub there: bool,
}

/// A pane that is there.
impl From<Pane> for Caller {
    fn from(pane: Pane) -> Caller {
        Caller { pane, there: true }
    }
}

/// What came of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handled {
    /// The answer to send back, or why it was refused.
    pub answer: Result<String, String>,
    /// `None` when all is as it was.
    pub change: Option<Change>,
}

/// See the module.
#[derive(Debug, Default)]
pub struct Service {
    store: Store,
}

impl Service {
    /// Do what `request` from `caller` asks.
    pub fn handle(&mut self, caller: impl Into<Caller>, request: Request) -> Handled {
        match self.run(caller.into(), request) {
            Ok((answer, change)) => Handled { answer: Ok(answer), change },
            Err(refusal) => Handled { answer: Err(refusal.to_string()), change: None },
        }
    }

    /// No review was started, or read from a file.
    pub fn is_empty(&self) -> bool {
        self.store.is_empty()
    }

    /// The reviews as they are now.
    pub fn reviews(&self) -> Reviews {
        self.store.reviews()
    }

    /// What the person does with a review, of whichever pane it is. No message
    /// can ask for it.
    pub fn dismiss(&mut self, review: &ReviewId) -> Option<Change> {
        self.store.forget(review).then(|| Change::Dismissed(review.clone()))
    }

    /// The person took `to` for the place of location `i` of `finding`.
    pub fn rebind(&mut self, review: &ReviewId, finding: &FindingId, i: usize, to: Location) -> Result<Change, String> {
        self.store.rebind(review, finding, i, to).map_err(|e| e.to_string())?;
        Ok(Change::Moved { review: review.clone(), finding: finding.clone() })
    }

    /// The person says that `findings` are `status`; `to` whom, when they are
    /// assigned.
    pub fn say(&mut self, review: &ReviewId, findings: &[FindingId], status: Status, to: Option<String>) -> Result<Change, String> {
        self.store.say(review, findings, status, to).map(|()| Change::Said(review.clone())).map_err(|e| e.to_string())
    }

    /// The person looked at `findings` again: whether that passed, or that
    /// they did not after all.
    pub fn checked(&mut self, review: &ReviewId, findings: &[FindingId], passed: Option<bool>) -> Result<Change, String> {
        self.store.checked(review, findings, passed).map(|()| Change::Said(review.clone())).map_err(|e| e.to_string())
    }

    /// The person took `findings` for issues of their own, or not any more.
    pub fn set_apart(&mut self, review: &ReviewId, findings: &[FindingId], apart: bool) -> Result<Change, String> {
        self.store.set_apart(review, findings, apart).map(|()| Change::Said(review.clone())).map_err(|e| e.to_string())
    }

    fn run(&mut self, Caller { pane, there }: Caller, request: Request) -> Result<(String, Option<Change>), Refusal> {
        Ok(match request {
            Request::Start { .. } if !there => return Err(Refusal::NoPane(pane)),
            Request::Start { new } => {
                let review = self.store.start(pane, new)?;
                (json(&Started { review: review.clone() })?, Some(Change::Started(review)))
            }
            Request::Describe { review } => (json(&self.store.get(&review)?.header())?, None),
            Request::Contributor { review, name, role } => {
                let token = self.store.contributor(pane, &review, Reviewer { name: Some(name.clone()), role })?;
                (json(&Joined { review: review.clone(), name, token })?, Some(Change::Joined(review)))
            }
            Request::Add { review, token, finding, bindings } => {
                let first = self.store.get(&review)?.items.is_empty();
                published(self.store.publish(Sender { pane, token }, &review, finding, bindings)?, review, first)?
            }
            Request::Import { review, item } => {
                let first = self.store.get(&review)?.items.is_empty();
                published(self.store.import(pane, &review, *item)?, review, first)?
            }
            Request::Status { review, token, finding, status, to, note } => {
                let id = self.store.stand(Sender { pane, token }, &review, &finding, (status, to, note))?;
                (self.said(&review, &id)?, Some(Change::Said(review)))
            }
            Request::Verify { review, token, finding, passed, note } => {
                let id = self.store.verify(Sender { pane, token }, &review, &finding, (passed, note))?;
                (self.said(&review, &id)?, Some(Change::Said(review)))
            }
            Request::Kept { root, suite, run } => (json(&Kept { review: self.store.of_run(pane, &root, suite.as_deref(), &run).cloned() })?, None),
            Request::Attempt { review, attempt } => {
                let (result, undone) = self.store.attempt(pane, &review, *attempt)?;
                let kept = self.store.get(&review)?;
                let undone = undone.iter().filter_map(|id| Some(kept.reference(kept.item(id)?))).collect();
                (json(&Tried { result, undone })?, (result != Published::Unchanged).then_some(Change::Said(review)))
            }
            Request::Attempts { review, from } => {
                let (attempts, next) = some(&self.store.get(&review)?.attempts, from)?;
                (json(&Attempts { attempts, next })?, None)
            }
            Request::Prove { review, token, finding, build } => {
                let id = self.store.prove(Sender { pane, token }, &review, &finding, &build)?;
                (self.said(&review, &id)?, Some(Change::Said(review)))
            }
            Request::Read { review, token, from } => (self.page(&review, &Sender { pane, token }, from)?, None),
            Request::Finish { review } => {
                let findings = self.store.finish(pane, &review)?;
                (json(&Finished { findings })?, Some(Change::Finished(review)))
            }
            Request::Dismiss { review } => {
                self.store.dismiss(pane, &review)?;
                (json(&Dismissed { review: review.clone() })?, Some(Change::Dismissed(review)))
            }
        })
    }

    /// How `finding` of `review` stands.
    fn said(&self, review: &ReviewId, finding: &FindingId) -> Result<String, Refusal> {
        let review = self.store.get(review)?;
        let item = review.item(finding).ok_or_else(|| Refusal::Invalid(format!("{} has no finding {}", review.id, finding.id)))?;
        json(&Said { finding: review.reference(item), status: item.status(), verification: standing::verified(item.verification.as_ref()).into() })
    }

    /// The findings of `review` from number `from` on, for `who`.
    fn page(&self, review: &ReviewId, who: &Sender, from: usize) -> Result<String, Refusal> {
        let you = self.store.reads(who, review)?;
        let review = self.store.get(review)?;
        let (findings, next) = some(&review.items, from)?;
        json(&Page { review: review.header(), you, findings, next })
    }
}

/// Those of `all` from number `from` on, at least one and as many as fit an
/// answer, and where the next ones start.
fn some<T: Clone + Serialize>(all: &[Arc<T>], from: usize) -> Result<(Vec<T>, Option<usize>), Refusal> {
    let mut some = Vec::new();
    let mut size = 0;
    for one in all.iter().skip(from) {
        size += json(one.as_ref())?.len();
        if size > PAGE && !some.is_empty() {
            break;
        }
        some.push(T::clone(one));
    }
    let next = Some(from.saturating_add(some.len())).filter(|&n| n < all.len());
    Ok((some, next))
}

/// The answer to a finding that came in, and what it changed.
fn published((finding, result): (FindingId, Published), review: ReviewId, first: bool) -> Result<(String, Option<Change>), Refusal> {
    let change = (result != Published::Unchanged).then_some(Change::Published { review, finding, first });
    Ok((json(&Added { result })?, change))
}

fn json(value: &impl Serialize) -> Result<String, Refusal> {
    serde_json::to_string(value).map_err(|e| Refusal::Invalid(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{ME, finding, new};
    use crate::wire;

    fn add(review: &ReviewId, id: &str, sequence: u64) -> Request {
        let (finding, bindings) = finding(id, sequence, "Title");
        Request::Add { review: review.clone(), token: None, finding, bindings }
    }

    #[test]
    fn a_message_says_what_changed() {
        let mut s = Service::default();
        let started = s.handle(ME, Request::Start { new: new() });
        let review = wire::answer::<Started>(&started.answer.unwrap()).unwrap().review;
        assert_eq!(started.change, Some(Change::Started(review.clone())));
        let published = |finding: &str, first| Some(Change::Published { review: review.clone(), finding: FindingId::new(0, finding), first });
        assert_eq!(s.handle(ME, add(&review, "a", 1)).change, published("a", true));
        assert_eq!(s.handle(ME, add(&review, "b", 1)).change, published("b", false));
        assert_eq!(s.handle(ME, add(&review, "a", 1)), Handled { answer: Ok("{\"result\":\"unchanged\"}".into()), change: None });
        let refused = s.handle(ME, add(&review, "a", 0));
        assert_eq!((refused.answer, refused.change), (Err("a is at sequence 1 already; 0 is out of order".into()), None));
        let header: crate::Header = wire::answer(&s.handle(ME, Request::Describe { review: review.clone() }).answer.unwrap()).unwrap();
        assert_eq!((header.title.as_str(), header.reviewers[0].name(), header.findings), ("Checkout review", "reviewer", 2));
        let finished = s.handle(ME, Request::Finish { review: review.clone() });
        assert_eq!(finished, Handled { answer: Ok("{\"findings\":2}".into()), change: Some(Change::Finished(review.clone())) });
        let gone = s.handle(ME, Request::Dismiss { review: review.clone() });
        assert_eq!(gone, Handled { answer: Ok("{\"review\":\"r_1\"}".into()), change: Some(Change::Dismissed(review.clone())) });
        assert!(s.handle(ME, Request::Read { review: review.clone(), token: None, from: 0 }).answer.unwrap_err().contains("no review r_1"));
        assert_eq!(s.dismiss(&review), None);
    }

    #[test]
    fn a_contributor_gets_its_token_once_and_no_answer_has_it_after() {
        let mut s = Service::default();
        s.handle(ME, Request::Start { new: new() });
        let review = ReviewId::parse("r_1").unwrap();
        let joined = s.handle(ME, Request::Contributor { review: review.clone(), name: "perf".into(), role: None });
        assert_eq!(joined.change, Some(Change::Joined(review.clone())));
        let Joined { token, .. } = wire::answer(&joined.answer.unwrap()).unwrap();
        let from = Pane { pid: 7, pane: 9 };
        let (finding, bindings) = finding("a", 1, "A");
        let id = FindingId::new(1, "a");
        let added = s.handle(from, Request::Add { review: review.clone(), token: Some(token.clone()), finding, bindings });
        assert_eq!(added.change, Some(Change::Published { review: review.clone(), finding: id, first: true }), "from another pane");
        let said = s.handle(from, Request::Status { review: review.clone(), token: Some(token.clone()), finding: "a".into(), status: Status::Resolved, to: None, note: None });
        assert_eq!(said, Handled { answer: Ok(r#"{"finding":"perf/a","status":"resolved","verification":"unverified"}"#.into()), change: Some(Change::Said(review.clone())) });
        let said = s.handle(ME, Request::Verify { review: review.clone(), token: None, finding: "a".into(), passed: true, note: None });
        assert_eq!(said.answer.unwrap(), r#"{"finding":"perf/a","status":"resolved","verification":"verified"}"#);
        for request in [Request::Describe { review: review.clone() }, Request::Read { review: review.clone(), token: None, from: 0 }, Request::Finish { review }] {
            assert!(!s.handle(ME, request).answer.unwrap().contains(token.as_str()));
        }
        assert!(!format!("{s:?}").contains(token.as_str()));
    }

    #[test]
    fn a_long_review_is_read_in_pages() {
        let mut s = Service::default();
        s.handle(ME, Request::Start { new: new() });
        let review = ReviewId::parse("r_1").unwrap();
        for i in 0..40 {
            let (mut finding, bindings) = finding(&format!("f{i}"), 1, "Title");
            finding.evidence = "e".repeat(crate::limits::MAX_EVIDENCE);
            s.handle(ME, Request::Add { review: review.clone(), token: None, finding, bindings }).answer.unwrap();
        }
        let (mut from, mut ids, mut pages) = (Some(0), Vec::new(), 0);
        while let Some(at) = from {
            let text = s.handle(ME, Request::Read { review: review.clone(), token: None, from: at }).answer.unwrap();
            assert!(text.len() < 512 * 1024);
            let page: Page = wire::answer(&text).unwrap();
            ids.extend(page.findings.into_iter().map(|item| item.finding.id));
            (from, pages) = (page.next, pages + 1);
        }
        assert_eq!(ids, (0..40).map(|i| format!("f{i}")).collect::<Vec<_>>());
        assert!(pages > 1);
        let past: Page = wire::answer(&s.handle(ME, Request::Read { review, token: None, from: usize::MAX }).answer.unwrap()).unwrap();
        assert_eq!((past.findings.len(), past.next), (0, None));
    }
}
