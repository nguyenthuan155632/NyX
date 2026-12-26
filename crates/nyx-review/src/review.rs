//! A review: what is compared, as it was when the review began, who may add to
//! it, and what they found, in the order it came.

use std::fmt;
use std::sync::Arc;

use nyx_git::Diff;
use serde::{Deserialize, Serialize};

use crate::anchor::{Anchor, Binding, Resolution};
use crate::finding::{Finding, Location};
use crate::limits::{self, MAX_AGENT, MAX_PATH, MAX_TITLE};
use crate::origin::{Origin, Target};

/// The id of a review, such as `r_1`: a new one for each review as long as
/// NyX runs.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ReviewId(u64);

impl ReviewId {
    pub(crate) fn new(n: u64) -> ReviewId {
        ReviewId(n)
    }

    /// The id written as `text`.
    pub fn parse(text: &str) -> Result<ReviewId, String> {
        let digits = text.strip_prefix("r_").filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
        digits.and_then(|d| d.parse().ok()).map(ReviewId).ok_or_else(|| format!("{text:?} is not a review; one looks like r_1"))
    }
}

impl fmt::Display for ReviewId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "r_{}", self.0)
    }
}

impl TryFrom<String> for ReviewId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        ReviewId::parse(&text)
    }
}

impl From<ReviewId> for String {
    fn from(id: ReviewId) -> String {
        id.to_string()
    }
}

/// A terminal pane, as `NYX_PANE` names it: the app it belongs to and its
/// number there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pane {
    pub pid: u32,
    pub pane: u64,
}

impl Pane {
    /// The pane written as `<app pid>:<pane id>`.
    pub fn parse(text: &str) -> Option<Pane> {
        let digits = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
        let (pid, pane) = text.split_once(':').filter(|(pid, pane)| digits(pid) && digits(pane))?;
        Some(Pane { pid: pid.parse().ok()?, pane: pane.parse().ok()? })
    }
}

impl fmt::Display for Pane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.pid, self.pane)
    }
}

/// Who publishes: the name shown with what they found, and what a message has
/// to come with to be theirs. A review has a list of them, of which the first
/// one started it, and each finding says whose it is. For now only a pane is
/// asked for, so a review has one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Publisher {
    pub pane: Pane,
    /// `--agent` of `nyx review start`.
    pub agent: Option<String>,
}

/// What a review looks at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Comparison {
    /// Everything that differs from HEAD, untracked files too.
    Working,
    /// What is staged, against HEAD.
    Staged,
    /// HEAD against where it left `base`.
    Branch { base: String },
    /// One commit against its parent.
    Commit { commit: String },
    /// A pull request of the repository's GitHub.
    PullRequest { number: u64 },
}

/// The state of what is compared when the review began.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    /// The branch, unless HEAD was detached; of a pull request, its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The commit of HEAD, none before the first one; of a pull request, the
    /// last one pushed to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The commit the base's name stood for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// The commit the diff of a branch, a commit or a pull request starts
    /// from; none for a commit without a parent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_base: Option<String>,
    /// Of the diff of the working tree or of what is staged, which has no
    /// commit: its [`fingerprint`](crate::anchor::fingerprint).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
}

impl Comparison {
    /// In a few words: `feat/pay against main`.
    pub fn label(&self, at: &Snapshot) -> String {
        match self {
            Comparison::Working => "working tree".into(),
            Comparison::Staged => "staged changes".into(),
            Comparison::Branch { base } => format!("{} against {base}", at.branch.as_deref().unwrap_or("HEAD")),
            Comparison::Commit { commit } => format!("commit {}", short(commit)),
            Comparison::PullRequest { number } => format!("#{number}"),
        }
    }

    pub(crate) fn check(&self, at: &Snapshot) -> Result<(), String> {
        let sha = |name: &str, value: &Option<String>| match value {
            Some(v) if !(4..=64).contains(&v.len()) || !v.bytes().all(|b| b.is_ascii_hexdigit()) => Err(format!("{name} is not a commit")),
            _ => Ok(()),
        };
        sha("snapshot.head", &at.head)?;
        sha("snapshot.base", &at.base)?;
        sha("snapshot.merge_base", &at.merge_base)?;
        sha("snapshot.fingerprint", &at.fingerprint)?;
        at.branch.iter().try_for_each(|b| limits::line("snapshot.branch", b, MAX_PATH))?;
        match self {
            Comparison::Branch { base } => {
                limits::line("comparison.base", base, MAX_PATH)?;
                if base.starts_with('-') || at.head.is_none() || at.merge_base.is_none() {
                    return Err("a review of a branch needs its base, its commit and the one it starts from".into());
                }
                Ok(())
            }
            Comparison::Commit { commit } => sha("comparison.commit", &Some(commit.clone())),
            Comparison::PullRequest { number } => {
                if !(1..=u64::from(u32::MAX)).contains(number) || at.head.is_none() || at.base.is_none() || at.merge_base.is_none() {
                    return Err("a review of a pull request needs its number, its commits and the one it starts from".into());
                }
                Ok(())
            }
            Comparison::Working | Comparison::Staged => Ok(()),
        }
    }
}

/// The first digits of a commit, as git shows it.
pub(crate) fn short(sha: &str) -> &str {
    sha.get(..7).unwrap_or(sha)
}

/// Whether more is to come.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Open,
    /// Nothing can be added any more.
    Finished,
}

/// What the person made of a finding. Only ever changed by them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    /// Nothing yet.
    #[default]
    Open,
}

impl Status {
    /// As the filter of the findings knows it: `is:open`.
    pub fn name(self) -> &'static str {
        match self {
            Status::Open => "open",
        }
    }
}

/// A location whose lines went elsewhere, as the person said. What the agent
/// said, and the text it is tied to, stay as they are beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moved {
    /// An index in `Finding::locations`.
    pub location: usize,
    pub to: Location,
}

/// A finding in a review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub finding: Finding,
    /// What became of each of its locations, in their order.
    pub bindings: Vec<Binding>,
    /// Whose it is: an index in `Review::publishers`.
    pub by: usize,
    /// The locations the person gave another place, once for each at most.
    pub moved: Vec<Moved>,
    pub status: Status,
}

impl Item {
    pub fn new(finding: Finding, bindings: Vec<Binding>, by: usize) -> Item {
        Item { finding, bindings, by, moved: Vec::new(), status: Status::default() }
    }

    /// Location `i`: where the person said it is, or else the agent.
    pub fn location(&self, i: usize) -> Option<&Location> {
        self.moved.iter().find(|m| m.location == i).map(|m| &m.to).or_else(|| self.finding.locations.get(i))
    }

    /// The lines of location `i` as they were in what was reviewed, when they
    /// were there.
    pub fn anchor(&self, i: usize) -> Option<&Anchor> {
        match self.bindings.get(i)? {
            Binding::Bound(anchor) => Some(anchor),
            Binding::Unavailable { .. } => None,
        }
    }

    /// The location that stands for the finding, with its binding.
    pub fn primary(&self) -> Option<(&Location, &Binding)> {
        self.finding.primary().and_then(|i| Some((self.location(i)?, self.bindings.get(i)?)))
    }

    /// Take `to` for the place of location `i`; its own place takes back what
    /// was said before. The text it is tied to stays, so only a place with as
    /// many lines will do, on the same side, and of a file: lines that the
    /// diff does not show any more are still in one.
    pub(crate) fn rebind(&mut self, i: usize, to: Location) -> Result<(), String> {
        let from = self.finding.locations.get(i).ok_or("the finding has no such location")?;
        self.anchor(i).ok_or("the location never had lines to look for")?;
        to.check("the new place")?;
        let lines = |l: &Location| l.range().1 - l.range().0;
        if lines(&to) != lines(from) || to.side().is_some_and(|side| from.side() != Some(side)) {
            return Err("the new place is not one of the same lines".into());
        }
        let own = to == *from;
        self.moved.retain(|m| m.location != i);
        if !own {
            self.moved.push(Moved { location: i, to });
        }
        Ok(())
    }

    /// Where its location `i` is in `diff` now. `None` when there is no such
    /// location, or it is one of a file.
    pub fn in_diff(&self, i: usize, diff: &Diff) -> Option<Resolution> {
        let (location, binding) = (self.location(i)?, self.bindings.get(i)?);
        location.side()?;
        Some(match binding {
            Binding::Bound(anchor) => anchor.in_diff(location, diff),
            Binding::Unavailable { reason } => Resolution::Unavailable(reason.clone()),
        })
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        self.finding.check()?;
        if self.bindings.len() != self.finding.locations.len() {
            return Err("not every location has a binding".into());
        }
        self.finding.locations.iter().zip(&self.bindings).try_for_each(|(location, binding)| match binding {
            Binding::Bound(anchor) => anchor.check(location),
            Binding::Unavailable { reason } => limits::line("reason", reason, MAX_TITLE),
        })
    }
}

/// A review as NyX keeps it. Findings are shared, so that whoever shows them
/// can hold a review while the next one comes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub id: ReviewId,
    /// The top folder of the repository.
    pub root: String,
    pub title: String,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    pub origin: Origin,
    /// Never empty: the first one started the review.
    pub publishers: Vec<Publisher>,
    pub state: State,
    /// In the order they first came.
    pub items: Vec<Arc<Item>>,
}

impl Review {
    /// Which publisher a message from `pane` is of.
    pub fn publisher(&self, pane: Pane) -> Option<usize> {
        self.publishers.iter().position(|p| p.pane == pane)
    }

    pub fn item(&self, finding: &str) -> Option<&Arc<Item>> {
        self.items.iter().find(|i| i.finding.id == finding)
    }

    /// The name of who found `item`.
    pub fn agent(&self, item: &Item) -> Option<&str> {
        self.publishers.get(item.by).and_then(|p| p.agent.as_deref())
    }

    /// The target that location `i` of `item` is once it was found.
    pub fn target(&self, item: &Item, i: usize) -> Option<Target> {
        let location = item.location(i)?;
        let (start, end) = location.range();
        Some(Target { review: self.id.clone(), finding: item.finding.id.clone(), path: location.path().into(), side: location.side(), start, end })
    }

    /// All but the findings.
    pub fn header(&self) -> Header {
        Header {
            review: self.id.clone(),
            root: self.root.clone(),
            title: self.title.clone(),
            agent: self.publishers.first().and_then(|p| p.agent.clone()),
            comparison: self.comparison.clone(),
            snapshot: self.snapshot.clone(),
            origin: self.origin.clone(),
            state: self.state,
            findings: self.items.len(),
        }
    }
}

/// What a review is, without its findings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub review: ReviewId,
    pub root: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    pub origin: Origin,
    pub state: State,
    /// How many it has.
    pub findings: usize,
}

/// The name of an agent, as `--agent` gives it.
pub(crate) fn check_agent(agent: Option<&str>) -> Result<(), String> {
    agent.map_or(Ok(()), |a| limits::line("agent", a, MAX_AGENT))
}
