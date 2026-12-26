//! What other parts of NyX may build on: where findings come from, and which
//! one the person is looking at. Both are kept to what a review itself needs.
//!
//! - Who has findings of its own, such as a run of tests in a browser, is a
//!   [`Source`]. It says who found them, what they are of and the findings,
//!   and has to publish them as an agent does: start a review with its
//!   [`Origin`], or be let into one as a contributor, tie each finding to the
//!   code ([`source::bind`](crate::source::bind)), and send it. All limits
//!   and checks of a finding hold for it too. The results of such a run are
//!   one: [`swarm::Results`](crate::swarm::Results).
//! - Who points at the finding a person is looking at, and speaks of it, gets
//!   a [`Target`]. It only reads: what the person then wants done goes
//!   through [`Service`](crate::Service) like anything else.

use serde::{Deserialize, Serialize};

use crate::anchor::Resolution;
use crate::finding::{Finding, Side};
use crate::limits::{self, MAX_TITLE};
use crate::review::ReviewId;
use crate::reviewer::FindingId;

/// Where the findings of a review come from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// An agent that reviews, through `nyx review add`.
    #[default]
    Agent,
    /// A file, through `nyx review import`.
    Import,
    /// A [`Source`], by what it says its findings are of.
    Run(String),
}

impl Origin {
    /// What the review says of it; nothing of an agent, as most are.
    pub fn label(&self) -> Option<&str> {
        match self {
            Origin::Agent => None,
            Origin::Import => Some("imported"),
            Origin::Run(of) => Some(of),
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        if let Origin::Run(of) = self { limits::line("origin", of, MAX_TITLE) } else { Ok(()) }
    }
}

/// Something other than an agent that has findings, such as a run of tests in
/// a browser that failed. See the module for what whoever has one does.
pub trait Source {
    /// The name shown as the reviewer.
    fn name(&self) -> &str;

    /// What its findings are of, in a line, for [`Origin::Run`]: "browser run
    /// 12, checkout".
    fn label(&self) -> String;

    /// What it found since the last call. A finding it says again (same id,
    /// higher sequence) changes the one there. What shows it, such as the step
    /// that failed and the end of a log, goes into [`Finding::evidence`] as
    /// text, at most 16 KB of it, with nothing in it that a page keeps from
    /// being read.
    fn findings(&mut self) -> Vec<Finding>;
}

/// The finding a person is looking at, and the code it is about: what "this
/// one" means to whoever is asked about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub review: ReviewId,
    pub finding: FindingId,
    /// The name of who found it.
    pub reviewer: String,
    /// The top folder of the repository.
    pub root: String,
    /// From there.
    pub path: String,
    /// `None` for a file rather than a diff.
    pub side: Option<Side>,
    pub start: u32,
    pub end: u32,
    /// Whether the lines are there. Unless this is
    /// [`Resolved`](Resolution::Resolved), what is at that place is something
    /// else, and nobody points at it.
    pub now: Resolution,
    /// The finding in a sentence or two, on one line, to say aloud or show.
    pub says: String,
}

/// Most letters of [`Target::says`].
const SAYS: usize = 300;

/// `f` in a sentence or two.
pub(crate) fn says(f: &Finding) -> String {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = words(&f.title);
    let end = if title.ends_with(['.', '!', '?']) { "" } else { "." };
    let mut text = format!("{}, {}: {title}{end} {}", f.severity.name(), f.confidence.name(), words(&f.impact));
    if let Some((at, _)) = text.char_indices().nth(SAYS) {
        // Whole words, and that there is more.
        text.truncate(text[..at].rfind(' ').unwrap_or(at));
        text.push('…');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anchor::{Anchor, Place};
    use crate::store::tests::{ME, finding, new};
    use crate::{Binding, By, NewReview, Published, Store};

    /// Runs whose failures are findings.
    struct Runs(Vec<Finding>);

    impl Source for Runs {
        fn name(&self) -> &str {
            "browser"
        }

        fn label(&self) -> String {
            "browser run 12".into()
        }

        fn findings(&mut self) -> Vec<Finding> {
            std::mem::take(&mut self.0)
        }
    }

    #[test]
    fn a_source_publishes_as_an_agent_does() {
        let failed = |sequence, title: &str| Finding { evidence: "step 3: click Pay\n500 /orders".into(), ..finding("login", sequence, title).0 };
        let mut runs = Runs(vec![failed(1, "Login fails"), failed(2, "Login fails twice")]);
        let mut store = Store::default();
        let id = store.start(ME, NewReview { agent: Some(runs.name().into()), origin: Origin::Run(runs.label()), ..new() }).unwrap();
        let mut bindings = finding("login", 1, "").1;
        bindings[1] = Binding::Bound(Anchor::new((Some("src/checkout.ts".into()), Some("src/checkout.ts".into())), &["a", "b", "c", "d", "e"]));
        let results: Vec<_> = runs.findings().into_iter().map(|f| store.publish(ME, &id, f, bindings.clone()).unwrap().1).collect();
        assert_eq!(results, [Published::Added, Published::Updated]);
        let review = store.get(&id).unwrap();
        assert_eq!((review.items.len(), review.origin.label(), review.items[0].finding.evidence.lines().count()), (1, Some("browser run 12"), 2));

        // And whoever points at it has all that takes.
        let here = Resolution::Resolved(Place::File);
        let target = review.target(&review.items[0], 1, &here).unwrap();
        assert_eq!((target.finding, target.reviewer.as_str(), target.root.as_str()), (FindingId::new(0, "login"), "browser", "/work/shop"));
        assert_eq!((target.path.as_str(), target.side, target.start, target.end, target.now), ("src/checkout.ts", Some(Side::New), 41, 45, here));
        assert_eq!(target.says, "high, reproduced: Login fails twice. One checkout creates two orders.");
        assert_eq!(review.target(&review.items[0], 1, &Resolution::Stale).unwrap().now, Resolution::Stale);
        assert_eq!(review.target(&review.items[0], 2, &Resolution::Stale), None);
        assert_eq!(review.name(By::Reviewer(0)), "browser");
    }

    #[test]
    fn what_is_said_of_a_finding_is_short_and_one_line() {
        let mut f = finding("a", 1, "It fails!").0;
        f.impact = "Many\nwords ".repeat(80);
        let text = says(&f);
        assert!(text.starts_with("high, reproduced: It fails! Many words Many") && (text.ends_with("words…") || text.ends_with("Many…")), "{text}");
        assert!(text.chars().count() <= SAYS + 1 && !text.contains('\n'));
    }

    #[test]
    fn a_label_is_one_line() {
        let label = |of: &str| NewReview { origin: Origin::Run(of.into()), ..new() }.check();
        assert!(label("run 1").is_ok() && label("a\nb").unwrap_err().contains("one line") && label("").is_err());
    }
}
