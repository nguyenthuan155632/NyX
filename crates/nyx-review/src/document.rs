//! A whole review as a file: `nyx review export` writes it and `nyx review
//! import` reads it. It has what was found and what each location was tied to,
//! but no path of the machine it was made on: a review belongs to the
//! repository it is imported in, and shows only what it still finds there. What
//! the person made of it here, such as a new place for lines that moved, is not
//! in it either.

use serde::{Deserialize, Serialize};

use crate::finding::{self, VERSION};
use crate::limits::{MAX_FINDINGS, MAX_REVIEW};
use crate::origin::Origin;
use crate::review::{Comparison, Header, Item, Snapshot, State};
use crate::store::NewReview;
use crate::wire::Entry;

/// What `format` says, so that another JSON file is not taken for a review.
const FORMAT: &str = "nyx-review";

/// See the module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub format: String,
    pub version: u32,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    pub state: State,
    pub findings: Vec<Entry>,
}

impl Document {
    pub fn new(review: Header, findings: Vec<Entry>) -> Document {
        Document {
            format: FORMAT.into(),
            version: VERSION,
            title: review.title,
            agent: review.agent,
            comparison: review.comparison,
            snapshot: review.snapshot,
            state: review.state,
            findings,
        }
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
        for (i, entry) in doc.findings.iter().enumerate() {
            let item = Item::new(entry.finding.clone(), entry.bindings.clone(), 0);
            item.check().map_err(|e| format!("findings[{i}]: {e}"))?;
            if doc.findings[..i].iter().any(|e| e.finding.id == entry.finding.id) {
                return Err(format!("findings[{i}]: {} is there twice", entry.finding.id));
            }
        }
        Ok(doc)
    }

    /// The review to start for it in the repository at `root`.
    pub fn review(&self, root: &str) -> NewReview {
        NewReview {
            root: root.into(),
            title: self.title.clone(),
            agent: self.agent.clone(),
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
    use crate::{Store, wire};

    fn document() -> Document {
        let mut s = Store::default();
        let id = s.start(ME, new()).unwrap();
        let mut findings = Vec::new();
        for (f, bindings) in [finding("a", 4, "First"), finding("b", 1, "Second")] {
            s.publish(ME, &id, f.clone(), bindings.clone()).unwrap();
            findings.push(wire::Entry { finding: f, bindings });
        }
        s.finish(ME, &id).unwrap();
        Document::new(s.get(&id).unwrap().header(), findings)
    }

    #[test]
    fn a_review_comes_back_as_it_was() {
        let doc = document();
        let json = serde_json::to_vec_pretty(&doc).unwrap();
        assert!(!String::from_utf8_lossy(&json).contains("/work/shop"), "no path of this machine");
        let back = Document::parse(&json).unwrap();
        assert_eq!(back, doc);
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
        assert!(parse(&|v| v["findings"][1]["finding"]["id"] = "a".into()).contains("a is there twice"));
        assert!(Document::parse(b"[]").unwrap_err().contains("the review is not valid"));
    }
}
