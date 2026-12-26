//! A review: what is compared, as it was when the review began, who may add to
//! it, and what they found, in the order it came.

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::attempt::Attempt;
use crate::anchor::Resolution;
use crate::item::Item;
use crate::limits::{self, MAX_PATH};
use crate::origin::{self, Origin, Target};
use crate::reviewer::{By, FindingId, PERSON, Reviewer, UNNAMED};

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

/// What a review looks at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Comparison {
    /// Everything that differs from HEAD, untracked files too.
    Working,
    /// What is staged, against HEAD.
    Staged,
    /// The branch the review began on, or HEAD when that was detached,
    /// against where it left `base`: a branch, a tag, or a commit's whole id.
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
            Comparison::Branch { base } => {
                // A base that is no branch is the commit it was.
                let base = if at.base.as_ref() == Some(base) { short(base) } else { base };
                format!("{} against {base}", at.branch.as_deref().unwrap_or("HEAD"))
            }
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

/// A review as NyX keeps it. Findings are shared, so that whoever shows them
/// can hold a review while the next one comes in. Who may add to it is not in
/// here: that is the store's alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub id: ReviewId,
    /// The top folder of the repository.
    pub root: String,
    pub title: String,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    pub origin: Origin,
    /// Never empty: the first one started the review. None ever goes.
    pub reviewers: Vec<Reviewer>,
    pub state: State,
    /// In the order they first came.
    pub items: Vec<Arc<Item>>,
    /// What runs of browser tests tried, of one suite, in the order it came in:
    /// see [`Review::tried`].
    pub attempts: Vec<Arc<Attempt>>,
}

impl Review {
    /// The review that `header` is of, with `items`.
    pub fn new(header: Header, items: Vec<Item>) -> Review {
        let Header { review: id, root, title, reviewers, comparison, snapshot, origin, state, .. } = header;
        Review { id, root, title, comparison, snapshot, origin, reviewers, state, items: items.into_iter().map(Arc::new).collect(), attempts: Vec::new() }
    }

    /// The same with what was tried.
    pub fn with(self, attempts: Vec<Attempt>) -> Review {
        Review { attempts: attempts.into_iter().map(Arc::new).collect(), ..self }
    }

    pub fn item(&self, id: &FindingId) -> Option<&Arc<Item>> {
        self.items.iter().find(|i| i.is(id))
    }

    /// How many of its findings still need the person: all that are not
    /// settled ([`Item::is_settled`]), so also those that somebody is at.
    pub fn left(&self) -> usize {
        self.items.iter().filter(|i| !i.is_settled()).count()
    }

    /// The name of who found `item`; `None` when it has none.
    pub fn agent(&self, item: &Item) -> Option<&str> {
        self.reviewers.get(item.by).and_then(|r| r.name.as_deref())
    }

    /// Who said something, by name; the person is [`PERSON`].
    pub fn name(&self, by: By) -> &str {
        match by {
            By::Person => PERSON,
            By::Reviewer(i) => self.reviewers.get(i).map_or(UNNAMED, Reviewer::name),
        }
    }

    /// What a command calls `item`: its id, and before it, for one of a
    /// contributor, the name of that and a slash.
    pub fn reference(&self, item: &Item) -> String {
        if item.by == 0 { item.finding.id.clone() } else { format!("{}/{}", self.name(By::Reviewer(item.by)), item.finding.id) }
    }

    /// The finding that reviewer `who` calls `text`: `NAME/ID`, or an id,
    /// which is their own when they have one of that id, else the only one.
    /// An index in `items`.
    pub fn named(&self, text: &str, who: usize) -> Result<usize, String> {
        // An id has no slash in it, a name may.
        let (name, id) = text.rsplit_once('/').map_or((None, text), |(name, id)| (Some(name), id));
        let of = |by: usize| name.is_none_or(|n| self.name(By::Reviewer(by)).eq_ignore_ascii_case(n));
        let all: Vec<usize> = (0..self.items.len()).filter(|&i| self.items[i].finding.id == id && of(self.items[i].by)).collect();
        match all.as_slice() {
            [] => Err(format!("{} has no finding {text}", self.id)),
            [one] => Ok(*one),
            several => several.iter().copied().find(|&i| self.items[i].by == who).ok_or_else(|| {
                let names: Vec<String> = several.iter().map(|&i| self.reference(&self.items[i])).collect();
                format!("several reviewers have a finding {text}: say which, as in {}", names.join(" or "))
            }),
        }
    }

    /// Location `i` of `item`, which was found to be at `now`, for whoever
    /// points at it.
    pub fn target(&self, item: &Item, i: usize, now: &Resolution) -> Option<Target> {
        let location = item.location(i)?;
        let (start, end) = location.range();
        Some(Target {
            review: self.id.clone(),
            finding: item.id(),
            reviewer: self.name(By::Reviewer(item.by)).into(),
            root: self.root.clone(),
            path: location.path().into(),
            side: location.side(),
            start,
            end,
            now: now.clone(),
            says: origin::says(&item.finding),
        })
    }

    /// All but the findings.
    pub fn header(&self) -> Header {
        Header {
            review: self.id.clone(),
            root: self.root.clone(),
            title: self.title.clone(),
            reviewers: self.reviewers.clone(),
            comparison: self.comparison.clone(),
            snapshot: self.snapshot.clone(),
            origin: self.origin.clone(),
            state: self.state,
            findings: self.items.len(),
            attempts: self.attempts.len(),
        }
    }
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// What a review is, without its findings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub review: ReviewId,
    pub root: String,
    pub title: String,
    /// Who found what is in it; the first one started it.
    pub reviewers: Vec<Reviewer>,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    pub origin: Origin,
    pub state: State,
    /// How many it has.
    pub findings: usize,
    /// How many attempts of browser tests; not said of a review without any.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub attempts: usize,
}
