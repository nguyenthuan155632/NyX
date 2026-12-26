//! The one place reviews change: NyX gives it each message and shows what it
//! says has changed. It knows no window, so all of it runs in a test.

use serde::Serialize;

use crate::finding::Location;
use crate::review::{Pane, ReviewId};
use crate::store::{Published, Refusal, Reviews, Store};
use crate::wire::{Added, Dismissed, Elsewhere, Entry, Finished, Page, Request, Started};

/// Most bytes of findings in one answer; a client reads at most 1 MiB.
const PAGE: usize = 256 * 1024;

/// What a message did to the reviews.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Started(ReviewId),
    /// A finding is new or says something else; `first` when it is the first
    /// one of its review.
    Published { review: ReviewId, finding: String, first: bool },
    Finished(ReviewId),
    /// The person said where the lines of a finding are now.
    Moved { review: ReviewId, finding: String },
    /// It is gone, with everything in it.
    Dismissed(ReviewId),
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
    /// Do what `request` from `pane` asks.
    pub fn handle(&mut self, pane: Pane, request: Request) -> Handled {
        match self.run(pane, request) {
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
    pub fn rebind(&mut self, review: &ReviewId, finding: &str, i: usize, to: Location) -> Result<Change, String> {
        self.store.rebind(review, finding, i, to).map_err(|e| e.to_string())?;
        Ok(Change::Moved { review: review.clone(), finding: finding.into() })
    }

    fn run(&mut self, pane: Pane, request: Request) -> Result<(String, Option<Change>), Refusal> {
        Ok(match request {
            Request::Start { new } => {
                let review = self.store.start(pane, new)?;
                (json(&Started { review: review.clone() })?, Some(Change::Started(review)))
            }
            Request::Describe { review } => (json(&self.store.get(&review)?.header())?, None),
            Request::Add { review, finding, bindings } => {
                let id = finding.id.clone();
                let first = self.store.get(&review)?.items.is_empty();
                let result = self.store.publish(pane, &review, finding, bindings)?;
                let change = (result != Published::Unchanged).then_some(Change::Published { review, finding: id, first });
                (json(&Added { result })?, change)
            }
            Request::Read { review, from } => (self.page(&review, from)?, None),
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

    /// The findings of `review` from number `from` on: at least one, and as
    /// many as fit.
    fn page(&self, review: &ReviewId, from: usize) -> Result<String, Refusal> {
        let review = self.store.get(review)?;
        let (mut findings, mut moved) = (Vec::new(), Vec::new());
        let mut size = 0;
        for item in review.items.iter().skip(from) {
            let entry = Entry { finding: item.finding.clone(), bindings: item.bindings.clone() };
            size += json(&entry)?.len();
            if size > PAGE && !findings.is_empty() {
                break;
            }
            moved.extend(item.moved.iter().map(|m| Elsewhere { finding: from + findings.len(), place: m.clone() }));
            findings.push(entry);
        }
        let next = Some(from.saturating_add(findings.len())).filter(|&n| n < review.items.len());
        json(&Page { review: review.header(), findings, moved, next })
    }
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
        Request::Add { review: review.clone(), finding, bindings }
    }

    #[test]
    fn a_message_says_what_changed() {
        let mut s = Service::default();
        let started = s.handle(ME, Request::Start { new: new() });
        let review = wire::answer::<Started>(&started.answer.unwrap()).unwrap().review;
        assert_eq!(started.change, Some(Change::Started(review.clone())));
        let published = |finding: &str, first| Some(Change::Published { review: review.clone(), finding: finding.into(), first });
        assert_eq!(s.handle(ME, add(&review, "a", 1)).change, published("a", true));
        assert_eq!(s.handle(ME, add(&review, "b", 1)).change, published("b", false));
        assert_eq!(s.handle(ME, add(&review, "a", 1)), Handled { answer: Ok("{\"result\":\"unchanged\"}".into()), change: None });
        let refused = s.handle(ME, add(&review, "a", 0));
        assert_eq!((refused.answer, refused.change), (Err("a is at sequence 1 already; 0 is out of order".into()), None));
        let header: crate::Header = wire::answer(&s.handle(ME, Request::Describe { review: review.clone() }).answer.unwrap()).unwrap();
        assert_eq!((header.title.as_str(), header.agent.as_deref(), header.findings), ("Checkout review", Some("reviewer"), 2));
        let finished = s.handle(ME, Request::Finish { review: review.clone() });
        assert_eq!(finished, Handled { answer: Ok("{\"findings\":2}".into()), change: Some(Change::Finished(review.clone())) });
        let gone = s.handle(ME, Request::Dismiss { review: review.clone() });
        assert_eq!(gone, Handled { answer: Ok("{\"review\":\"r_1\"}".into()), change: Some(Change::Dismissed(review.clone())) });
        assert!(s.handle(ME, Request::Read { review: review.clone(), from: 0 }).answer.unwrap_err().contains("no review r_1"));
        assert_eq!(s.dismiss(&review), None);
    }

    #[test]
    fn a_long_review_is_read_in_pages() {
        let mut s = Service::default();
        s.handle(ME, Request::Start { new: new() });
        let review = ReviewId::parse("r_1").unwrap();
        for i in 0..40 {
            let (mut finding, bindings) = finding(&format!("f{i}"), 1, "Title");
            finding.evidence = "e".repeat(crate::limits::MAX_EVIDENCE);
            s.handle(ME, Request::Add { review: review.clone(), finding, bindings }).answer.unwrap();
        }
        let (mut from, mut ids, mut pages) = (Some(0), Vec::new(), 0);
        while let Some(at) = from {
            let text = s.handle(ME, Request::Read { review: review.clone(), from: at }).answer.unwrap();
            assert!(text.len() < 512 * 1024);
            let page: Page = wire::answer(&text).unwrap();
            ids.extend(page.findings.into_iter().map(|e| e.finding.id));
            (from, pages) = (page.next, pages + 1);
        }
        assert_eq!(ids, (0..40).map(|i| format!("f{i}")).collect::<Vec<_>>());
        assert!(pages > 1);
        let past: Page = wire::answer(&s.handle(ME, Request::Read { review, from: usize::MAX }).answer.unwrap()).unwrap();
        assert_eq!((past.findings.len(), past.next), (0, None));
    }
}
