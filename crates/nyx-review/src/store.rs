//! The reviews NyX has, in memory only, and who may change them. A finding is
//! added by whoever started its review or by a contributor that one let in,
//! once for each reviewer and id, and only forwards: the same message again
//! changes nothing, and one from before the last is refused.
//!
//! What was made of a finding since, its [`Standing`] and its
//! [`Verification`], is said by its reviewer, by the one who started the
//! review, or by the person ([`standing`](crate::standing) has who says
//! what). None of it goes when the reviewer sends the finding again, but for
//! what was checked, and none of it changes what the reviewer wrote.

use std::fmt;
use std::sync::Arc;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::anchor::Binding;
use crate::attempt::Attempt;
use crate::finding::{Finding, Location};
use crate::item::Item;
use crate::limits::{self, MAX_ATTEMPTS, MAX_CONTRIBUTORS, MAX_FINDINGS, MAX_HELD, MAX_PATH, MAX_REVIEWS, MAX_TITLE};
use crate::origin::Origin;
use crate::proof::{self, Proof};
use crate::review::{Comparison, Pane, Review, ReviewId, Snapshot, State};
use crate::reviewer::{self, By, FindingId, Reviewer, Sender, Token};
use crate::standing::{Standing, Status, Verification};
use crate::swarm;

/// All reviews, oldest first, as they are at one moment. Cheap to clone.
pub type Reviews = Arc<[Arc<Review>]>;

/// A review to start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewReview {
    /// The top folder of the repository, with no link in it.
    pub root: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub comparison: Comparison,
    pub snapshot: Snapshot,
    #[serde(default)]
    pub origin: Origin,
}

impl NewReview {
    /// Whether every part is within its bounds.
    pub fn check(&self) -> Result<(), String> {
        limits::line("root", &self.root, MAX_PATH)?;
        if !self.root.starts_with('/') {
            return Err("root is not an absolute path".into());
        }
        limits::line("title", &self.title, MAX_TITLE)?;
        reviewer::check_name(self.agent.as_deref())?;
        self.origin.check()?;
        self.comparison.check(&self.snapshot)
    }
}

/// What came of a finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Published {
    Added,
    /// It took the place of the one with its id.
    Updated,
    /// The same as the one there.
    Unchanged,
}

/// Why something was not done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoReview(ReviewId),
    /// Another pane started it, and no token came with the message.
    NotYours(ReviewId),
    /// The token is of no contributor of it.
    NoContributor(ReviewId),
    Finished(ReviewId),
    /// An older sequence than the one there, or the same with other content.
    OutOfOrder { finding: String, have: u64, got: u64 },
    /// It has [`MAX_FINDINGS`].
    Full(ReviewId),
    /// Its findings would have more than [`MAX_HELD`] bytes.
    TooMuch(ReviewId),
    /// No review begins in a pane that NyX does not have.
    NoPane(Pane),
    /// The finding is of another reviewer than the contributor that asks.
    NotTheirs(String),
    /// Only the person says this of a finding.
    PersonOnly(Status),
    /// The person said this of the finding, and it is theirs to take back.
    Said { finding: String, status: Status },
    /// What was tried does not say whether the finding is gone, and why.
    Unproven { finding: String, why: String },
    /// Something in it is out of bounds.
    Invalid(String),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NoReview(id) => write!(f, "there is no review {id}; NyX keeps the last {MAX_REVIEWS} until it quits"),
            Refusal::NotYours(id) => write!(f, "{id} was started in another pane; only that one can add to it, finish it or dismiss it, and a contributor with its token (--as)"),
            Refusal::NoContributor(id) => write!(f, "no contributor of {id} has this token; the pane that started {id} gets one with nyx review contributor"),
            Refusal::Finished(id) => write!(f, "{id} is finished; start another review to add to"),
            Refusal::OutOfOrder { finding, have, got } if have == got => {
                write!(f, "{finding} has other content with sequence {got} already; send a change with a higher one")
            }
            Refusal::OutOfOrder { finding, have, got } => write!(f, "{finding} is at sequence {have} already; {got} is out of order"),
            Refusal::Full(id) => write!(f, "{id} has {MAX_FINDINGS} findings, which is the most there can be"),
            Refusal::TooMuch(id) => write!(f, "the findings of {id} would have more than {} MB, which is the most there can be; start another review", MAX_HELD >> 20),
            Refusal::NoPane(pane) => write!(f, "this NyX has no pane {pane}; a review begins in the pane it is started in"),
            Refusal::NotTheirs(finding) => write!(f, "{finding} is of another reviewer; a contributor changes only its own findings"),
            Refusal::PersonOnly(status) => write!(f, "only the person says that a finding is {}, in the Git panel", status.name()),
            Refusal::Said { finding, status } => write!(f, "the person said that {finding} is {}, and only they take that back", status.name()),
            Refusal::Unproven { finding, why } => write!(f, "{finding} is not checked by this: {why}"),
            Refusal::Invalid(why) => f.write_str(why),
        }
    }
}

/// The time as attempts have it, in ms since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
}

/// A review, and what a message has to come with to be of one of its
/// reviewers.
#[derive(Debug)]
struct Kept {
    review: Arc<Review>,
    /// Of the first one.
    pane: Pane,
    /// Of the others, in their order. Nothing else has them.
    tokens: Vec<Token>,
    /// The bytes of its findings ([`Item::size`]).
    held: usize,
}

impl Kept {
    /// Which reviewer `from` is.
    fn who(&self, from: &Sender) -> Result<usize, Refusal> {
        match &from.token {
            Some(token) => self.tokens.iter().position(|t| t == token).map(|i| i + 1).ok_or_else(|| Refusal::NoContributor(self.review.id.clone())),
            None if from.pane == self.pane => Ok(0),
            None => Err(Refusal::NotYours(self.review.id.clone())),
        }
    }

    /// The same, for what is only done while the review is open.
    fn open(&self, from: &Sender) -> Result<usize, Refusal> {
        let who = self.who(from)?;
        if self.review.state == State::Finished { Err(Refusal::Finished(self.review.id.clone())) } else { Ok(who) }
    }

    /// The same, for what only the one who started it does.
    fn started(&self, from: &Sender) -> Result<(), Refusal> {
        if self.who(from)? == 0 { Ok(()) } else { Err(Refusal::NotYours(self.review.id.clone())) }
    }

    fn items(&mut self) -> &mut Vec<Arc<Item>> {
        &mut Arc::make_mut(&mut self.review).items
    }

    /// The finding that `from` calls `finding` and may say something of, and
    /// who `from` is.
    fn theirs(&self, from: &Sender, finding: &str) -> Result<(usize, By), Refusal> {
        let who = self.who(from)?;
        let at = self.review.named(finding, who).map_err(Refusal::Invalid)?;
        if who != 0 && self.review.items[at].by != who {
            return Err(Refusal::NotTheirs(self.review.reference(&self.review.items[at])));
        }
        Ok((at, By::Reviewer(who)))
    }

    /// Change the findings `which`, all of them or, when there is one that
    /// is not there, none.
    fn change(&mut self, which: &[FindingId], change: impl Fn(&mut Item)) -> Result<(), Refusal> {
        let at = |id: &FindingId| self.review.items.iter().position(|item| item.is(id)).ok_or_else(|| Refusal::Invalid(format!("{} has no finding {}", self.review.id, id.id)));
        let all = which.iter().map(at).collect::<Result<Vec<usize>, _>>()?;
        let items = self.items();
        all.into_iter().for_each(|i| change(Arc::make_mut(&mut items[i])));
        Ok(())
    }
}

/// See the module.
#[derive(Debug, Default)]
pub struct Store {
    reviews: Vec<Kept>,
    /// How many were started.
    started: u64,
}

impl Store {
    /// Start a review that `pane` can add to. The oldest finished one goes
    /// when there are too many, or else the oldest: an agent that is gone
    /// never finishes its own.
    pub fn start(&mut self, pane: Pane, new: NewReview) -> Result<ReviewId, Refusal> {
        new.check().map_err(Refusal::Invalid)?;
        if self.reviews.len() >= MAX_REVIEWS {
            let old = self.reviews.iter().position(|k| k.review.state == State::Finished).unwrap_or(0);
            self.reviews.remove(old);
        }
        self.started += 1;
        let id = ReviewId::new(self.started);
        let review = Arc::new(Review {
            id: id.clone(),
            root: new.root,
            title: new.title,
            comparison: new.comparison,
            snapshot: new.snapshot,
            origin: new.origin,
            reviewers: vec![Reviewer { name: new.agent, role: None }],
            state: State::Open,
            items: Vec::new(),
            attempts: Vec::new(),
        });
        self.reviews.push(Kept { review, pane, tokens: Vec::new(), held: 0 });
        Ok(id)
    }

    /// Let another reviewer in, and give the token it publishes with. Only
    /// who started the review does that, while it is open.
    pub fn contributor(&mut self, from: impl Into<Sender>, id: &ReviewId, new: Reviewer) -> Result<Token, Refusal> {
        let kept = self.kept(id)?;
        let from = from.into();
        kept.started(&from)?;
        kept.open(&from)?;
        if new.name.is_none() {
            return Err(Refusal::Invalid("a contributor needs a name".into()));
        }
        new.check().map_err(Refusal::Invalid)?;
        if kept.review.reviewers.iter().any(|r| r.is_like(&new)) {
            return Err(Refusal::Invalid(format!("{id} has a reviewer called {} already", new.name())));
        }
        if kept.tokens.len() >= MAX_CONTRIBUTORS {
            return Err(Refusal::Invalid(format!("{id} has {MAX_CONTRIBUTORS} contributors, which is the most there can be")));
        }
        let token = Token::fresh().map_err(Refusal::Invalid)?;
        kept.tokens.push(token.clone());
        Arc::make_mut(&mut kept.review).reviewers.push(new);
        Ok(token)
    }

    /// Add `finding`, whose locations are bound as `bindings` says, to review
    /// `id`, or put it in the place of the one its reviewer gave this id.
    pub fn publish(&mut self, from: impl Into<Sender>, id: &ReviewId, finding: Finding, bindings: Vec<Binding>) -> Result<(FindingId, Published), Refusal> {
        let kept = self.kept(id)?;
        let by = kept.open(&from.into())?;
        kept.put(Item::new(finding, bindings, by))
    }

    /// Add `item` as it was in another review, with what was said of it.
    /// Only to one that is imported, as nobody is asked whether they said so.
    pub fn import(&mut self, from: impl Into<Sender>, id: &ReviewId, mut item: Item) -> Result<(FindingId, Published), Refusal> {
        let kept = self.kept(id)?;
        let from = from.into();
        kept.started(&from)?;
        kept.open(&from)?;
        if kept.review.origin != Origin::Import {
            return Err(Refusal::Invalid(format!("{id} is not imported; its findings are added one by one")));
        }
        item.check_proof(kept.review.attempts.iter().map(|a| &**a)).map_err(Refusal::Invalid)?;
        // Nobody looked in a time to come, and nothing would count against it.
        if let Some(at) = item.verification.as_mut().and_then(|v| v.at.as_mut()) {
            *at = now().min(*at);
        }
        kept.put(item)
    }

    /// Close review `id` to more findings and contributors; how many
    /// findings it has.
    pub fn finish(&mut self, from: impl Into<Sender>, id: &ReviewId) -> Result<usize, Refusal> {
        let kept = self.kept(id)?;
        let from = from.into();
        kept.started(&from)?;
        kept.open(&from)?;
        Arc::make_mut(&mut kept.review).state = State::Finished;
        Ok(kept.review.items.len())
    }

    /// Forget review `id`, which `from` started, finished or not: its
    /// findings, and the text of the code they are tied to.
    pub fn dismiss(&mut self, from: impl Into<Sender>, id: &ReviewId) -> Result<(), Refusal> {
        self.kept(id)?.started(&from.into())?;
        self.forget(id);
        Ok(())
    }

    /// The reviewer `from` says that the finding it calls `finding` is
    /// `status`, also in a review that is finished: most is made good after.
    pub fn stand(&mut self, from: impl Into<Sender>, id: &ReviewId, finding: &str, (status, to, note): (Status, Option<String>, Option<String>)) -> Result<FindingId, Refusal> {
        let kept = self.kept(id)?;
        let (at, by) = kept.theirs(&from.into(), finding)?;
        if status.is_the_persons() {
            return Err(Refusal::PersonOnly(status));
        }
        let standing = Standing { status, to, by: Some(by), note };
        standing.check().map_err(Refusal::Invalid)?;
        let item = &kept.review.items[at];
        // The person's word stays. That they took it for an issue, or gave it
        // to somebody, is no reason not to go on with it, and it is still so
        // when whoever went on opens it again.
        let was = item.status();
        let persons = item.standing.by == Some(By::Person) && (was.is_settled() || status == Status::Open);
        if was != Status::Open && (was == Status::Dismissed || persons) {
            return Err(Refusal::Said { finding: kept.review.reference(item), status: was });
        }
        let which = item.id();
        Arc::make_mut(&mut kept.items()[at]).stand_for_now(standing);
        Ok(which)
    }

    /// The reviewer `from` looked again at the finding it calls `finding`.
    pub fn verify(&mut self, from: impl Into<Sender>, id: &ReviewId, finding: &str, (passed, note): (bool, Option<String>)) -> Result<FindingId, Refusal> {
        let kept = self.kept(id)?;
        let (at, by) = kept.theirs(&from.into(), finding)?;
        crate::standing::check_note(note.as_deref()).map_err(Refusal::Invalid)?;
        let which = kept.review.items[at].id();
        Arc::make_mut(&mut kept.items()[at]).verification = Some(Verification { passed, by, note, attempt: None, at: None });
        Ok(which)
    }

    // What a run of browser tests tried (`attempt`), and what follows of it.

    /// Keep `attempt` with review `id`, once however often it comes. The
    /// findings that were taken for gone and failed again in it are not any
    /// more: which ones. A check that an attempt had shown stands only as long
    /// as [`prove`](Store::prove) would say the same again.
    pub fn attempt(&mut self, from: impl Into<Sender>, id: &ReviewId, attempt: Attempt) -> Result<(Published, Vec<FindingId>), Refusal> {
        let kept = self.kept(id)?;
        let from = from.into();
        kept.started(&from)?;
        kept.open(&from)?;
        attempt.check().map_err(Refusal::Invalid)?;
        let have = &kept.review.attempts;
        if let Some(one) = have.first().filter(|one| !attempt.is_of(one.suite.as_deref(), &one.run)) {
            let of = |a: &Attempt| a.suite.as_deref().map_or(format!("{}, which has no suite", a.run), |s| format!("the suite {s}"));
            return Err(Refusal::Invalid(format!("{id} has the attempts of {}; those of {} go into another review", of(one), of(&attempt))));
        }
        if let Some(was) = have.iter().find(|a| a.is(&attempt.id())) {
            let same = **was == attempt;
            return if same { Ok((Published::Unchanged, Vec::new())) } else { Err(Refusal::Invalid(format!("{id} has {} already, and it was another: an attempt never changes", attempt.id()))) };
        }
        if have.len() >= MAX_ATTEMPTS {
            return Err(Refusal::Invalid(format!("{id} has {MAX_ATTEMPTS} attempts, which is the most there can be")));
        }
        let held = kept.held + attempt.size();
        if held > MAX_HELD {
            return Err(Refusal::TooMuch(id.clone()));
        }
        kept.held = held;
        Arc::make_mut(&mut kept.review).attempts.push(Arc::new(attempt.clone()));
        Ok((Published::Added, kept.undo(&attempt)))
    }

    /// Whether what was tried shows that the finding `from` calls `finding` is
    /// gone on `build`. When it does not say, nothing changes.
    pub fn prove(&mut self, from: impl Into<Sender>, id: &ReviewId, finding: &str, build: &str) -> Result<FindingId, Refusal> {
        // As the name of a build is taken from results.
        let build = &swarm::one_line(build);
        let kept = self.kept(id)?;
        let (at, by) = kept.theirs(&from.into(), finding)?;
        let review = Arc::clone(&kept.review);
        let item = &review.items[at];
        let name = || review.reference(item);
        let check = review.check_of(item);
        let assertion = check.as_ref().map(|c| c.assertion).unwrap_or_default();
        // Asked about a build from before the repair.
        let is_old = |a: &Attempt| item.is_taken_for_gone() && check.as_ref().is_some_and(|c| !c.undoes(a, item.verification.as_ref()));
        let mut now = Item::clone(item);
        match review.proof(item, build) {
            None => return Err(Refusal::Unproven { finding: name(), why: "it is not of a run of browser tests that this review has; say what your check came to with --result".into() }),
            Some(Proof::Incomplete(why)) => return Err(Refusal::Unproven { finding: name(), why }),
            Some(Proof::Passed(a)) => now.verification = Some(Verification { passed: true, by, note: Some(proof::note(a, assertion)), attempt: Some(a.id()), at: None }),
            Some(Proof::Failed(a)) if is_old(a) => return Err(Refusal::Unproven { finding: name(), why: format!("it failed on {build}, in {}, and that is older than what says that it is gone", a.id()) }),
            Some(Proof::Failed(a)) => now.fails_again(by, proof::note(a, assertion), a.id()),
        }
        kept.items()[at] = Arc::new(now);
        Ok(item.id())
    }

    /// The last review of the repository at `root` that `pane` can add the
    /// attempts of this suite to, or of this run when it has none.
    pub fn of_run(&self, pane: Pane, root: &str, suite: Option<&str>, run: &str) -> Option<&ReviewId> {
        let of = |k: &&Kept| k.pane == pane && k.review.state == State::Open && k.review.root == root && k.review.attempts.first().is_some_and(|a| a.is_of(suite, run));
        self.reviews.iter().rev().find(of).map(|k| &k.review.id)
    }

    // What the person does. A review that is finished is still theirs to
    // read, so all of it goes there too.

    /// Forget review `id`; whether it was there.
    pub fn forget(&mut self, id: &ReviewId) -> bool {
        let before = self.reviews.len();
        self.reviews.retain(|k| k.review.id != *id);
        self.reviews.len() < before
    }

    /// Location `i` of `finding` is at `to` now.
    pub fn rebind(&mut self, id: &ReviewId, finding: &FindingId, i: usize, to: Location) -> Result<(), Refusal> {
        let kept = self.kept(id)?;
        let mut item = Item::clone(kept.review.item(finding).ok_or_else(|| Refusal::Invalid(format!("{id} has no finding {}", finding.id)))?);
        item.rebind(i, to).map_err(Refusal::Invalid)?;
        kept.change(std::slice::from_ref(finding), |was| was.clone_from(&item))
    }

    /// The findings `which` are `status`; `to` whom, when they are assigned.
    pub fn say(&mut self, id: &ReviewId, which: &[FindingId], status: Status, to: Option<String>) -> Result<(), Refusal> {
        let standing = Standing { status, to, by: Some(By::Person), note: None };
        standing.check().map_err(Refusal::Invalid)?;
        self.kept(id)?.change(which, |item| item.stand(standing.clone()))
    }

    /// They looked again at the findings `which`: whether that passed, or
    /// that they did not after all.
    pub fn checked(&mut self, id: &ReviewId, which: &[FindingId], passed: Option<bool>) -> Result<(), Refusal> {
        let kept = self.kept(id)?;
        let review = Arc::clone(&kept.review);
        let at = |item: &Item| review.check_of(item).map(|_| now());
        kept.change(which, |item| item.verification = passed.map(|passed| Verification { passed, by: By::Person, note: None, attempt: None, at: at(item) }))
    }

    /// The findings `which` are issues of their own, or may be like others
    /// again.
    pub fn set_apart(&mut self, id: &ReviewId, which: &[FindingId], apart: bool) -> Result<(), Refusal> {
        self.kept(id)?.change(which, |item| item.apart = apart)
    }

    /// Which reviewer of `id` `from` is, for what it calls a finding: also
    /// from another pane, where one without a token reads as the first.
    pub(crate) fn reads(&self, from: &Sender, id: &ReviewId) -> Result<usize, Refusal> {
        let kept = self.reviews.iter().find(|k| k.review.id == *id).ok_or_else(|| Refusal::NoReview(id.clone()))?;
        if from.token.is_some() { kept.who(from) } else { Ok(0) }
    }

    pub fn get(&self, id: &ReviewId) -> Result<&Arc<Review>, Refusal> {
        self.reviews.iter().map(|k| &k.review).find(|r| r.id == *id).ok_or_else(|| Refusal::NoReview(id.clone()))
    }

    pub fn is_empty(&self) -> bool {
        self.reviews.is_empty()
    }

    /// All of them.
    pub fn reviews(&self) -> Reviews {
        self.reviews.iter().map(|k| Arc::clone(&k.review)).collect()
    }

    fn kept(&mut self, id: &ReviewId) -> Result<&mut Kept, Refusal> {
        self.reviews.iter_mut().find(|k| k.review.id == *id).ok_or_else(|| Refusal::NoReview(id.clone()))
    }
}

impl Kept {
    /// `attempt` came in: the findings that somebody took for gone, and that
    /// it shows are not. One that the person dismissed is theirs. A check that
    /// `attempt` takes the ground from, and shows no failure since, is none any
    /// more, and nothing else is said of its finding.
    fn undo(&mut self, attempt: &Attempt) -> Vec<FindingId> {
        let review = Arc::clone(&self.review);
        let mut undone = Vec::new();
        for (at, item) in review.items.iter().enumerate() {
            let v = item.verification.as_ref();
            let Some(check) = review.check_of(item).filter(|_| item.is_taken_for_gone()) else { continue };
            if item.status() != Status::Dismissed && check.undoes(attempt, v) {
                Arc::make_mut(&mut self.items()[at]).fails_again(By::Reviewer(0), proof::note(attempt, check.assertion), attempt.id());
                undone.push(item.id());
            } else if v.is_some_and(|v| check.lapsed(v).is_some()) {
                Arc::make_mut(&mut self.items()[at]).verification = None;
            }
        }
        undone
    }

    /// Add `item`, or put it in the place of the one with its reviewer and
    /// id.
    fn put(&mut self, item: Item) -> Result<(FindingId, Published), Refusal> {
        item.check(self.review.reviewers.len()).map_err(Refusal::Invalid)?;
        let id = item.id();
        let at = self.review.items.iter().position(|i| i.is(&id));
        // Without the one whose place it takes.
        let held = self.held - at.map_or(0, |at| self.review.items[at].size()) + item.size();
        let fits = if held > MAX_HELD { Err(Refusal::TooMuch(self.review.id.clone())) } else { Ok(()) };
        let Some(at) = at else {
            if self.review.items.len() >= MAX_FINDINGS {
                return Err(Refusal::Full(self.review.id.clone()));
            }
            fits?;
            self.held = held;
            self.items().push(Arc::new(item));
            return Ok((id, Published::Added));
        };
        let was = &self.review.items[at].finding;
        let (have, got) = (was.sequence, item.finding.sequence);
        // Said twice, it is bound as it was the first time.
        if have == got && *was == item.finding {
            return Ok((id, Published::Unchanged));
        }
        if got <= have {
            return Err(Refusal::OutOfOrder { finding: id.id, have, got });
        }
        fits?;
        self.held = held;
        Arc::make_mut(&mut self.items()[at]).update(item);
        Ok((id, Published::Updated))
    }
}

#[cfg(test)]
pub(crate) mod tests;
