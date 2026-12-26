//! A whole review as a file: `nyx review export` writes it and `nyx review
//! import` reads it. It has what was found and by whom, what each location was
//! tied to, and what was made of each finding since. It has no path of the
//! machine it was made on: a review belongs to the repository it is imported
//! in, and shows only what it still finds there. Nor has it a token: whoever
//! contributed there does not here.

use serde::{Deserialize, Serialize};

use crate::attempt::Attempt;
use crate::finding::{self, VERSION};
use crate::item::Item;
use crate::limits::{MAX_ATTEMPTS, MAX_CONTRIBUTORS, MAX_FINDINGS, MAX_HELD, MAX_REVIEW};
use crate::origin::Origin;
use crate::review::{Comparison, Header, Snapshot, State};
use crate::reviewer::Reviewer;
use crate::store::NewReview;

/// What `format` says, so that another JSON file is not taken for a review.
const FORMAT: &str = "nyx-review";

/// See the module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub format: String,
    pub version: u32,
    pub title: String,
    /// The first one started it.
    pub reviewers: Vec<Reviewer>,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    pub state: State,
    pub findings: Vec<Item>,
    /// What runs of browser tests tried. A review without any does not say so,
    /// so that an older NyX reads it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<Attempt>,
}

impl Document {
    pub fn new(review: Header, findings: Vec<Item>) -> Document {
        Document {
            format: FORMAT.into(),
            version: VERSION,
            title: review.title,
            reviewers: review.reviewers,
            comparison: review.comparison,
            snapshot: review.snapshot,
            state: review.state,
            findings,
            attempts: Vec::new(),
        }
    }

    /// The same with what was tried.
    pub fn with(self, attempts: Vec<Attempt>) -> Document {
        Document { attempts, ..self }
    }

    /// The review in `json`, all of it checked: nothing of one is imported
    /// when a part of it is wrong.
    pub fn parse(json: &[u8]) -> Result<Document, String> {
        if json.len() > MAX_REVIEW {
            return Err(format!("the review has {} bytes; at most {MAX_REVIEW} are taken", json.len()));
        }
        finding::version(json, "the review")?;
        let doc: Document = serde_json::from_slice(json).map_err(|e| format!("the review is not valid: {e}"))?;
        if doc.format != FORMAT {
            return Err(format!("the format is {:?}, not {FORMAT:?}", doc.format));
        }
        if doc.findings.len() > MAX_FINDINGS {
            return Err(format!("the review has {} findings; at most {MAX_FINDINGS} are taken", doc.findings.len()));
        }
        doc.review("/").check()?;
        doc.check_reviewers()?;
        for (i, item) in doc.findings.iter().enumerate() {
            item.check(doc.reviewers.len()).map_err(|e| format!("findings[{i}]: {e}"))?;
            if doc.findings[..i].iter().any(|other| other.is(&item.id())) {
                return Err(format!("findings[{i}]: {} is there twice", item.finding.id));
            }
        }
        doc.check_attempts()?;
        let held: usize = doc.findings.iter().map(Item::size).chain(doc.attempts.iter().map(Attempt::size)).sum();
        if held > MAX_HELD {
            return Err(format!("the findings have {held} bytes; at most {MAX_HELD} are taken"));
        }
        Ok(doc)
    }

    fn check_attempts(&self) -> Result<(), String> {
        if self.attempts.len() > MAX_ATTEMPTS {
            return Err(format!("the review has {} attempts; at most {MAX_ATTEMPTS} are taken", self.attempts.len()));
        }
        for (i, attempt) in self.attempts.iter().enumerate() {
            attempt.check().map_err(|e| format!("attempts[{i}]: {e}"))?;
            if self.attempts[..i].iter().any(|other| other.is(&attempt.id())) {
                return Err(format!("attempts[{i}]: {} is there twice", attempt.id()));
            }
            if !attempt.is_of(self.attempts[0].suite.as_deref(), &self.attempts[0].run) {
                return Err(format!("attempts[{i}] is of another suite than the first"));
            }
        }
        self.findings.iter().enumerate().try_for_each(|(i, item)| item.check_proof(&self.attempts).map_err(|e| format!("findings[{i}]: {e}")))
    }

    fn check_reviewers(&self) -> Result<(), String> {
        if self.reviewers.is_empty() || self.reviewers.len() > MAX_CONTRIBUTORS + 1 {
            return Err(format!("the review has {} reviewers; 1 to {} are taken", self.reviewers.len(), MAX_CONTRIBUTORS + 1));
        }
        for (i, reviewer) in self.reviewers.iter().enumerate() {
            reviewer.check().map_err(|e| format!("reviewers[{i}]: {e}"))?;
            if i > 0 && reviewer.name.is_none() {
                return Err(format!("reviewers[{i}] has no name"));
            }
            if self.reviewers[..i].iter().any(|other| other.is_like(reviewer)) {
                return Err(format!("reviewers[{i}]: {} is there twice", reviewer.name()));
            }
        }
        Ok(())
    }

    /// The review to start for it in the repository at `root`. The other
    /// reviewers come after the first, in their order, so that each finding
    /// finds its own.
    pub fn review(&self, root: &str) -> NewReview {
        NewReview {
            root: root.into(),
            title: self.title.clone(),
            agent: self.reviewers.first().and_then(|r| r.name.clone()),
            comparison: self.comparison.clone(),
            snapshot: self.snapshot.clone(),
            origin: Origin::Import,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{ME, finding, new};
    use crate::{FindingId, Sender, Status, Store};

    fn document() -> Document {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        let token = s.contributor(ME, &id, Reviewer { name: Some("perf".into()), role: Some("speed".into()) }).unwrap();
        for (from, (f, bindings)) in [(Sender::from(ME), finding("a", 4, "First")), (Sender { pane: ME, token: Some(token) }, finding("b", 1, "Second"))] {
            s.publish(from, &id, f, bindings).unwrap();
        }
        s.finish(ME, &id).unwrap();
        let second = [FindingId::new(1, "b")];
        s.say(&id, &second, Status::Assigned, Some("Kim".into())).unwrap();
        s.checked(&id, &second, Some(false)).unwrap();
        s.set_apart(&id, &second, true).unwrap();
        let review = s.get(&id).unwrap();
        Document::new(review.header(), review.items.iter().map(|i| Item::clone(i)).collect())
    }

    #[test]
    fn a_review_comes_back_as_it_was() {
        let doc = document();
        let json = serde_json::to_vec_pretty(&doc).unwrap();
        let text = String::from_utf8_lossy(&json);
        assert!(!text.contains("/work/shop") && !text.contains("c_"), "no path of this machine, and no token");
        let back = Document::parse(&json).unwrap();
        assert_eq!(back, doc);
        assert_eq!((back.findings[1].standing.to.as_deref(), back.reviewers[1].name()), (Some("Kim"), "perf"));
        let new = back.review("/other/shop");
        assert_eq!((new.root.as_str(), new.title.as_str(), new.origin, back.state), ("/other/shop", "Checkout review", Origin::Import, State::Finished));
    }

    #[test]
    fn a_file_is_trusted_no_more_than_a_message() {
        let parse = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut v = serde_json::to_value(document()).unwrap();
            change(&mut v);
            Document::parse(&serde_json::to_vec(&v).unwrap()).unwrap_err()
        };
        assert!(parse(&|v| v["version"] = 2.into()).contains("the review has version 2"));
        assert!(parse(&|v| v["format"] = "other".into()).contains("\"other\""));
        assert!(parse(&|v| v["owner"] = "me".into()).contains("unknown field `owner`"));
        assert!(parse(&|v| v["title"] = "".into()).contains("title is empty"));
        assert!(parse(&|v| v["findings"][1]["finding"]["locations"][0]["path"] = "/etc/passwd".into()).contains("findings[1]: locations[0].path"));
        assert!(parse(&|v| v["findings"][1]["bindings"] = serde_json::json!([])).contains("findings[1]: not every location"));
        assert!(parse(&|v| {
            v["findings"][1]["finding"]["id"] = "a".into();
            v["findings"][1]["reviewer"] = 0.into();
        })
        .contains("a is there twice"));
        assert!(parse(&|v| v["findings"][1]["reviewer"] = 2.into()).contains("findings[1]: it is of a reviewer that is not"));
        assert!(parse(&|v| v["findings"][1]["verification"]["by"] = serde_json::json!({"reviewer": 9})).contains("findings[1]: it is of a reviewer that is not"));
        assert!(parse(&|v| v["findings"][1]["standing"]["to"] = serde_json::Value::Null).contains("whom it is assigned to is not said"));
        assert!(parse(&|v| v["findings"][1]["standing"]["note"] = "a\u{1b}b".into()).contains("note has a control character"));
        assert!(parse(&|v| v["reviewers"] = serde_json::json!([])).contains("has 0 reviewers"));
        assert!(parse(&|v| v["reviewers"][1]["name"] = "Reviewer".into()).contains("Reviewer is there twice"));
        assert!(parse(&|v| v["reviewers"][1] = serde_json::json!({})).contains("reviewers[1] has no name"));
        assert!(parse(&|v| v["reviewers"][1]["token"] = "c_1".into()).contains("unknown field `token`"));
        assert!(Document::parse(b"[]").unwrap_err().contains("the review is not valid"));
    }
}
