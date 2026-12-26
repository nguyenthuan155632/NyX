//! What other parts of NyX may build on: where findings come from, and which
//! one the person is looking at. Both are kept to what a review itself needs.

use serde::{Deserialize, Serialize};

use crate::finding::{Finding, Side};
use crate::review::ReviewId;

/// Where the findings of a review come from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// An agent that reviews, through `nyx review add`.
    #[default]
    Agent,
    /// A file, through `nyx review import`.
    Import,
}

/// Something other than an agent that has findings, such as a run of tests in
/// a browser that failed. Its findings are checked and tied to the code as
/// those of an agent are: whoever has a source publishes them one by one, and
/// a finding it says again (same id, higher sequence) changes the one there.
pub trait Source {
    /// The name shown as the reviewer.
    fn name(&self) -> &str;

    /// What it found since the last call, with the evidence in each.
    fn findings(&mut self) -> Vec<Finding>;
}

/// The finding a person is looking at, and the code it is about: what "this
/// one" means to whoever is asked about it. Only made for a location that was
/// found where it says ([`Resolution::Resolved`](crate::Resolution)), and gone
/// as soon as it is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub review: ReviewId,
    pub finding: String,
    /// From the top folder of the repository.
    pub path: String,
    /// `None` for a file rather than a diff.
    pub side: Option<Side>,
    pub start: u32,
    pub end: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::{ME, finding, new};
    use crate::{Finding, Published, Store};

    /// Runs whose failures are findings.
    struct Runs(Vec<Finding>);

    impl Source for Runs {
        fn name(&self) -> &str {
            "browser"
        }

        fn findings(&mut self) -> Vec<Finding> {
            std::mem::take(&mut self.0)
        }
    }

    #[test]
    fn a_source_publishes_as_an_agent_does() {
        let mut runs = Runs(vec![finding("login", 1, "Login fails").0, finding("login", 2, "Login fails twice").0]);
        let mut store = Store::default();
        let id = store.start(ME, crate::NewReview { agent: Some(runs.name().into()), ..new() }).unwrap();
        let bindings = finding("login", 1, "").1;
        let results: Vec<_> = runs.findings().into_iter().map(|f| store.publish(ME, &id, f, bindings.clone()).unwrap()).collect();
        assert_eq!(results, [Published::Added, Published::Updated]);
        let review = store.get(&id).unwrap();
        assert_eq!((review.items.len(), review.agent(&review.items[0])), (1, Some("browser")));
        let target = review.target(&review.items[0], 1).unwrap();
        assert_eq!((target.finding.as_str(), target.path.as_str(), target.side, target.start, target.end), ("login", "src/checkout.ts", Some(Side::New), 41, 45));
        assert_eq!(review.target(&review.items[0], 2), None);
    }
}
