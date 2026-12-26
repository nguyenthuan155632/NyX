//! A finding in a review: what its reviewer wrote, the text each of its
//! locations is tied to, and what was made of it since. What the reviewer
//! wrote is never changed but by them; the rest is kept beside it.

use nyx_git::Diff;
use serde::{Deserialize, Serialize};

use crate::anchor::{Anchor, Binding, Resolution};
use crate::finding::{Finding, Location};
use crate::limits::{self, MAX_TITLE};
use crate::reviewer::{By, FindingId};
use crate::standing::{self, Standing, Status, Verification};

/// A location whose lines went elsewhere, as the person said. What the agent
/// said, and the text it is tied to, stay as they are beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moved {
    /// An index in `Finding::locations`.
    pub location: usize,
    pub to: Location,
}

/// A finding in a review. As JSON it is what `nyx review list` reads and what
/// a file of a review has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub finding: Finding,
    /// What became of each of its locations, in their order.
    pub bindings: Vec<Binding>,
    /// Whose it is: an index in `Review::reviewers`.
    #[serde(default, rename = "reviewer")]
    pub by: usize,
    /// The locations the person gave another place, once for each at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<Moved>,
    #[serde(default, skip_serializing_if = "Standing::is_default")]
    pub standing: Standing,
    /// None as long as nobody checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verification: Option<Verification>,
    /// The person said that it is an issue of its own, whatever it is like
    /// ([`alike`](crate::alike)).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apart: bool,
}

impl Item {
    pub fn new(finding: Finding, bindings: Vec<Binding>, by: usize) -> Item {
        Item { finding, bindings, by, moved: Vec::new(), standing: Standing::default(), verification: None, apart: false }
    }

    pub fn id(&self) -> FindingId {
        FindingId { by: self.by, id: self.finding.id.clone() }
    }

    pub fn is(&self, id: &FindingId) -> bool {
        self.by == id.by && self.finding.id == id.id
    }

    pub fn status(&self) -> Status {
        self.standing.status
    }

    /// Nothing is left to do about it. One that is said to be resolved is not
    /// when somebody looked again and it still happens.
    pub fn is_settled(&self) -> bool {
        let failed = self.verification.as_ref().is_some_and(|v| !v.passed);
        self.status().is_settled() && !(self.status() == Status::Resolved && failed)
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

    /// Its reviewer says something else now, `newer`. What was made of the
    /// finding stays; what somebody checked, and where its lines went, was
    /// of the one before.
    pub(crate) fn update(&mut self, newer: Item) {
        *self = Item { standing: std::mem::take(&mut self.standing), apart: self.apart, ..newer };
    }

    /// It is `standing` now.
    pub(crate) fn stand(&mut self, standing: Standing) {
        self.verification.take_if(|v| !standing::holds(v, standing.status));
        self.standing = standing;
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

    /// Whether every part is within its bounds, in a review of so many
    /// `reviewers`.
    pub(crate) fn check(&self, reviewers: usize) -> Result<(), String> {
        self.finding.check()?;
        if self.bindings.len() != self.finding.locations.len() {
            return Err("not every location has a binding".into());
        }
        self.finding.locations.iter().zip(&self.bindings).try_for_each(|(location, binding)| match binding {
            Binding::Bound(anchor) => anchor.check(location),
            Binding::Unavailable { reason } => limits::line("reason", reason, MAX_TITLE),
        })?;
        let said = [self.standing.by, self.verification.as_ref().map(|v| v.by)];
        let known = |by: &By| !matches!(by, By::Reviewer(i) if *i >= reviewers);
        if self.by >= reviewers || !said.iter().flatten().all(known) {
            return Err("it is of a reviewer that is not among those of the review".into());
        }
        self.standing.check()?;
        standing::check_note(self.verification.as_ref().and_then(|v| v.note.as_deref()))?;
        let mut again = Item { moved: Vec::new(), ..self.clone() };
        for m in &self.moved {
            again.rebind(m.location, m.to.clone())?;
        }
        if again.moved != self.moved { Err("a location is moved twice, or to where it was".into()) } else { Ok(()) }
    }
}
