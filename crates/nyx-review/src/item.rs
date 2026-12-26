//! A finding in a review: what its reviewer wrote, the text each of its
//! locations is tied to, and what was made of it since. What the reviewer
//! wrote is never changed but by them; the rest is kept beside it.

use serde::{Deserialize, Serialize};

use crate::anchor::{Anchor, Binding};
use crate::attempt::{Attempt, AttemptId};
use crate::finding::{Finding, Location};
use crate::limits::{self, MAX_TITLE};
use crate::proof::Check;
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
    /// What the person said of it, acknowledged or assigned, when a reviewer
    /// has said something since. That is their word still: it is what the
    /// finding goes back to when a reviewer opens it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<Standing>,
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
        Item { finding, bindings, by, moved: Vec::new(), standing: Standing::default(), person: None, verification: None, apart: false }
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

    /// Nothing is left to do about it: it is dismissed, or resolved. One that
    /// is said to be resolved is not when somebody looked again and it still
    /// happens. This is the one place that says so: what counts the findings
    /// that need the person, what dims them and what asks for a repair ask it.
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
        *self = Item { standing: std::mem::take(&mut self.standing), person: self.person.take(), apart: self.apart, ..newer };
    }

    /// It is `standing` now: the person says so, and whatever they said before
    /// is no more.
    pub(crate) fn stand(&mut self, standing: Standing) {
        self.verification.take_if(|v| !standing::holds(v, standing.status));
        (self.standing, self.person) = (standing, None);
    }

    /// A reviewer says that it is `standing` now. The person's word that it is
    /// an issue, or whose it is, stays under that.
    pub(crate) fn stand_for_now(&mut self, standing: Standing) {
        self.verification.take_if(|v| !standing::holds(v, standing.status));
        let was = std::mem::replace(&mut self.standing, standing);
        if was.by == Some(By::Person) && was.status != Status::Open {
            self.person = Some(was);
        }
        if self.status() == Status::Open
            && let Some(word) = self.person.take()
        {
            self.standing = word;
        }
    }

    /// `attempt` shows that it still happens. That a reviewer took it for
    /// resolved is no more so; what the person said is theirs to take back.
    pub(crate) fn fails_again(&mut self, by: By, note: String, attempt: AttemptId) {
        if self.status() == Status::Resolved && self.standing.by != Some(By::Person) {
            self.stand_for_now(Standing { by: Some(by), ..Standing::default() });
        }
        self.verification = Some(Verification { passed: false, by, note: Some(note), attempt: Some(attempt), at: None });
    }

    /// Whether somebody takes it for gone: it was checked, or said to be
    /// resolved.
    pub(crate) fn is_taken_for_gone(&self) -> bool {
        self.verification.as_ref().is_some_and(|v| v.passed) || self.status() == Status::Resolved
    }

    /// Whether the attempt that is said to have checked it is among
    /// `attempts`, and shows that: as it would have to be for the check to have
    /// come to be ([`Check::bears`]).
    pub(crate) fn check_proof<'a>(&'a self, attempts: impl IntoIterator<Item = &'a Attempt>) -> Result<(), String> {
        let Some((v, id)) = self.verification.as_ref().and_then(|v| Some((v, v.attempt.as_ref()?))) else { return Ok(()) };
        if Check::of(self, attempts).is_some_and(|check| check.bears(v)) { Ok(()) } else { Err(format!("{id} does not show what is said to be checked by it")) }
    }

    /// How many bytes its reviewer sent, with the text of its locations.
    pub(crate) fn size(&self) -> usize {
        serde_json::to_vec(&(&self.finding, &self.bindings)).map_or(usize::MAX, |json| json.len())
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
        if let Some(word) = &self.person {
            word.check()?;
            let is_word = word.by == Some(By::Person) && matches!(word.status, Status::Acknowledged | Status::Assigned);
            let is_under = matches!(self.standing.by, Some(By::Reviewer(_))) && matches!(self.status(), Status::Assigned | Status::Resolved);
            if !is_word || !is_under {
                return Err("what the person said of it before is nothing that a reviewer goes on from".into());
            }
        }
        standing::check_note(self.verification.as_ref().and_then(|v| v.note.as_deref()))?;
        if self.verification.as_ref().is_some_and(|v| v.at.is_some() && (v.by != By::Person || v.attempt.is_some())) {
            return Err("only a look of the person's own has a time".into());
        }
        let mut again = Item { moved: Vec::new(), ..self.clone() };
        for m in &self.moved {
            again.rebind(m.location, m.to.clone())?;
        }
        if again.moved != self.moved { Err("a location is moved twice, or to where it was".into()) } else { Ok(()) }
    }
}
