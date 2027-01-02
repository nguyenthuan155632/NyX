//! What someone may read. Every answer, page, notice and error goes through
//! here, and there is no second way to a text: whoever writes an answer gets a
//! [`Visible`] and never the state.

use std::collections::BTreeMap;

use crate::blind::scrub;
use crate::council::{Council, Head};
use crate::decision::Decision;
use crate::envelope::{Answer, Asked, Envelope};
use crate::evidence::{Evidence, Experiment};
use crate::ids::{BranchId, ClaimId, DecisionId, EvidenceId, ExperimentId, NoteId, SeatId, TaskId};
use crate::inbox::{Item, What};
use crate::plan::{Look, Standing};
use crate::seat::{Seat, Sure};
use crate::state::{Objective, Phase, State};
use crate::task::Task;
use crate::turn::{Note, Turn};

/// Who reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    Seat(SeatId, Sure),
    /// Whoever cannot be placed.
    Nobody,
    /// A paired phone. `told` is false while one of the agents is kept on the
    /// Mac: half a discussion would tell more than it hides.
    Phone {
        told: bool,
    },
    Person,
}

/// The state of a branch as far as one reader may know it.
#[derive(Clone, Copy)]
pub struct Visible<'a> {
    council: &'a Council,
    state: &'a State,
    reader: Reader,
}

/// A private note as its reader sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSeen<'a> {
    pub note: &'a Note,
    /// None: only that it was.
    pub text: Option<&'a str>,
}

impl Council {
    /// The one place where it is decided who reads what. A branch that is not
    /// there has nothing to read.
    pub fn visible_to(&self, branch: &BranchId, who: Reader) -> Option<Visible<'_>> {
        let state = self.state(branch)?;
        let reads = match who {
            Reader::Seat(seat, _) => state.seat(seat).is_some_and(|s| s.is_present()),
            Reader::Nobody => false,
            Reader::Phone { told } => told,
            Reader::Person => true,
        };
        reads.then_some(Visible { council: self, state, reader: who })
    }
}

impl<'a> Visible<'a> {
    pub fn head(&self) -> &'a Head {
        &self.council.head
    }

    pub fn reader(&self) -> Reader {
        self.reader
    }

    /// The seat that reads, if it is one.
    pub fn seat(&self) -> Option<SeatId> {
        match self.reader {
            Reader::Seat(seat, _) => Some(seat),
            _ => None,
        }
    }

    /// The seat that reads, if it is known: only it gets what is private.
    fn known(&self) -> Option<SeatId> {
        let Reader::Seat(seat, sure) = self.reader else {
            return None;
        };
        let known = sure.is_sure() && self.state.seat(seat).is_some_and(|s| s.sure.is_sure());
        known.then_some(seat)
    }

    /// If it is a seat that is known by its own word only.
    pub fn is_typed(&self) -> bool {
        self.seat().is_some() && self.known().is_none()
    }

    pub fn is_person(&self) -> bool {
        matches!(self.reader, Reader::Person | Reader::Phone { .. })
    }

    // What everyone in the Council knows.

    /// What most of the work is. Who is not known is not told of the thinking
    /// alone, in which it has no part.
    pub fn phase(&self) -> Phase {
        match self.state.phase {
            Phase::Alone if self.is_typed() => Phase::Talking,
            phase => phase,
        }
    }

    pub fn objective(&self) -> Option<&'a Objective> {
        self.state.objective()
    }

    pub fn mode(&self) -> crate::state::Mode {
        self.state.mode
    }

    pub fn policy(&self) -> crate::limits::Policy {
        self.state.policy
    }

    pub fn budget(&self) -> &'a crate::limits::Budget {
        &self.state.budget
    }

    pub fn seats(&self) -> &'a [Seat] {
        &self.state.seats
    }

    pub fn checks(&self) -> &'a [crate::task::Check] {
        &self.state.checks
    }

    pub fn ground(&self) -> &'a crate::state::Ground {
        &self.state.ground
    }

    pub fn decisions(&self) -> &'a [Decision] {
        &self.state.decisions
    }

    pub fn decision(&self, id: &str) -> Option<&'a Decision> {
        self.state.decisions.iter().find(|d| d.id.as_str() == id)
    }

    pub fn turns(&self) -> &'a [Turn] {
        &self.state.turns
    }

    pub fn turn(&self, id: &str) -> Option<&'a Turn> {
        self.state.turns.iter().find(|t| t.id.as_str() == id)
    }

    pub fn tasks(&self) -> &'a [Task] {
        &self.state.tasks
    }

    pub fn task(&self, id: &str) -> Option<&'a Task> {
        self.state.tasks.iter().find(|t| t.id.as_str() == id)
    }

    pub fn look(&self) -> Look<'a> {
        Look::of(self.state)
    }

    pub fn standing(&self) -> Standing {
        Standing::of(&self.council.head, self.state)
    }

    pub fn word(&self, d: &Decision) -> crate::word::Word {
        self.state.word(d)
    }

    pub fn is_in_plan(&self, d: &Decision) -> bool {
        self.state.is_in_plan(d)
    }

    pub fn reviews(&self) -> &'a [crate::task::TaskReview] {
        // What one found nobody hears before all are done.
        if !self.is_person() && self.state.reviews.iter().any(|r| r.open.is_none()) {
            return &[];
        }
        &self.state.reviews
    }

    pub fn joined(&self) -> Option<&'a crate::task::JoinedTree> {
        self.state.joined.as_ref()
    }

    pub fn landed(&self) -> Option<&'a crate::task::Landing> {
        self.state.landed.as_ref()
    }

    /// The talk about a point: who has the turn, and if it has ended. None of
    /// it is private.
    pub fn topic(&self, id: &DecisionId) -> crate::turn::Topic {
        self.state.topic(id)
    }

    /// If the person froze the whole talk.
    pub fn is_frozen(&self) -> bool {
        self.state.frozen
    }

    /// What is open below a task.
    pub fn open_below(&self, t: &Task) -> Vec<DecisionId> {
        crate::joinable::open_below(self.state, &self.look(), t)
    }

    pub fn review_questions(&self, id: &TaskId) -> Vec<crate::moves::Question> {
        crate::moves::review_questions(self.state, id)
    }

    /// Everything, for what is worked out for the person.
    pub(crate) fn for_person(&self) -> Option<&'a State> {
        self.is_person().then_some(self.state)
    }

    // What is private.

    /// A note: to its seat if that is known, to the person, and what of it was
    /// given to all. To anyone else there is none.
    pub fn note(&self, id: &NoteId) -> Option<NoteSeen<'a>> {
        let note = self.state.note(id)?;
        let who = self.state.seat(note.seat).map_or(0, |s| s.who());
        let own = self.known() == Some(note.seat) && note.occupant == who;
        if own || self.is_person() {
            return Some(NoteSeen { note, text: note.text.as_deref() });
        }
        note.shared.as_deref().map(|text| NoteSeen { note, text: Some(text) })
    }

    pub fn notes(&self) -> Vec<NoteSeen<'a>> {
        self.state.notes.iter().filter_map(|n| self.note(&n.id)).collect()
    }

    fn may_see(&self, e: &Evidence) -> bool {
        !e.private || self.is_person() || (e.by.is_some() && e.by == self.known())
    }

    pub fn evidence(&self) -> impl Iterator<Item = &'a Evidence> + '_ {
        self.state.evidence.iter().filter(|e| self.may_see(e))
    }

    pub fn piece(&self, id: &EvidenceId) -> Option<&'a Evidence> {
        self.state.evidence(id).filter(|e| self.may_see(e))
    }

    /// Who is not known sees an experiment when all have signed it.
    pub fn experiments(&self) -> impl Iterator<Item = &'a Experiment> + '_ {
        self.state
            .experiments
            .iter()
            .filter(|x| !self.is_typed() || x.running.is_some() || x.is_over())
    }

    pub fn experiment(&self, id: &ExperimentId) -> Option<&'a Experiment> {
        self.experiments().find(|x| x.id == *id)
    }

    /// Envelopes this reader may know of: those it was asked to answer, and
    /// those that are open. A seat that is not known is asked nothing sealed.
    pub fn envelopes(&self) -> impl Iterator<Item = &'a Envelope> + '_ {
        self.state.envelopes.iter().filter(|e| self.may_know(e))
    }

    fn may_know(&self, e: &Envelope) -> bool {
        // Results without names are for the person alone until it has judged.
        if e.asks == Asked::Review && !self.is_person() && !self.names_are_open() {
            return self.known().is_some_and(|s| e.from.contains(&s) && e.is_closed());
        }
        e.is_open()
            || self.is_person()
            || self.known().is_some_and(|s| e.from.contains(&s) && !e.dropped)
    }

    pub fn envelope(&self, id: &str) -> Option<&'a Envelope> {
        self.envelopes().find(|e| e.id.as_str() == id)
    }

    /// What is in an envelope: nothing while it is closed, and never what the
    /// person keeps back from others.
    pub fn answers(&self, e: &'a Envelope) -> BTreeMap<SeatId, Answer> {
        if !e.is_open() || !self.may_know(e) {
            return BTreeMap::new();
        }
        let mut answers = e.answers.clone();
        if !self.is_person() {
            for (seat, answer) in &mut answers {
                let held = e.held_back.get(seat).filter(|_| self.known() != Some(*seat));
                if let (Some(held), Answer::Proposal(p)) = (held, answer) {
                    p.claims.retain(|c| !held.contains(&c.id));
                }
            }
        }
        answers
    }

    /// If others are told that something was kept back: that, and not what.
    pub fn is_held_back(&self, e: &Envelope) -> bool {
        e.held_back.iter().any(|(seat, claims)| !claims.is_empty() && self.seat() != Some(*seat))
    }

    /// One claim that is published.
    pub fn claim(&self, id: &ClaimId) -> Option<(SeatId, crate::claim::Claim)> {
        self.envelopes().find_map(|e| {
            self.answers(e).into_iter().find_map(|(seat, answer)| match answer {
                Answer::Proposal(p) => {
                    p.claims.into_iter().find(|c| c.id == *id).map(|c| (seat, c))
                }
                _ => None,
            })
        })
    }

    /// The reader's own words in an envelope that is still closed.
    pub fn draft(&self, e: &Envelope) -> Option<&'a Answer> {
        let seat = self.known()?;
        let sealed = e.sealed.get(&seat).or_else(|| e.earlier.get(&seat))?;
        self.council.kept_apart.get(&sealed.hash)
    }

    /// If what the reader sealed is not there any more, and is wanted again.
    pub fn lost_its_draft(&self, e: &Envelope) -> bool {
        let sealed = self.known().is_some_and(|s| e.sealed.contains_key(&s));
        e.is_closed() && sealed && self.draft(e).is_none()
    }

    /// If the reader has to say again that its sealed answer holds.
    pub fn is_for_the_old_objective(&self, e: &Envelope) -> bool {
        self.known().is_some_and(|s| e.earlier.contains_key(&s))
    }

    /// If one of several answers came after private advice: that, and not
    /// whose.
    pub fn had_advice(&self, e: &Envelope) -> bool {
        e.is_open() && e.sealed.values().any(|s| s.knew.advice)
    }

    /// If an item is for the page of this reader.
    pub fn may_get(&self, item: &Item) -> bool {
        match &item.what {
            What::Note(id) => self.note(id).is_some(),
            What::Asked(id) => self.envelope(id.as_str()).is_some(),
            What::Experiment(id) => self.experiment(id).is_some(),
            _ => !item.private || !self.is_typed(),
        }
    }

    pub fn inbox(&self) -> Option<&'a crate::inbox::Inbox> {
        self.state.inbox.get(&self.seat()?)
    }

    /// Acts that wait until the person says who it was, for the person.
    pub fn unsure(&self) -> &'a [crate::state::Unsure] {
        if self.is_person() { &self.state.unsure } else { &[] }
    }

    // Names.

    fn names_are_open(&self) -> bool {
        self.state.blind.as_ref().is_none_or(|b| b.is_open())
    }

    /// What a seat is called for this reader. An agent hears only that it is
    /// another one, as a name invites deference, unless the person wants names.
    pub fn name(&self, seat: SeatId) -> String {
        if let Some(blind) = self.state.blind.as_ref().filter(|b| !b.is_open()) {
            return match self.seat() {
                Some(own) if own == seat => "you".to_owned(),
                Some(_) => "other".to_owned(),
                None => blind.letters.get(&seat).cloned().unwrap_or_default(),
            };
        }
        let program = || {
            let seat = self.state.seat(seat);
            seat.map_or_else(String::new, |s| s.agent.name().to_owned())
        };
        let twice =
            |name: &str| self.state.seats.iter().filter(|s| s.agent.name() == name).count() > 1;
        match self.seat() {
            Some(own) if own == seat => "you".to_owned(),
            Some(_) => {
                let names = self.head().start.as_ref().is_some_and(|s| s.names);
                match (names, self.state.seats.len()) {
                    (true, _) => program(),
                    (false, 2) => "other".to_owned(),
                    _ => seat.to_string(),
                }
            }
            None => {
                let name = program();
                if twice(&name) { format!("{name} ({seat})") } else { name }
            }
        }
    }

    /// A text without the signs of its author, as long as names are hidden.
    pub fn text(&self, text: &str) -> String {
        if self.names_are_open() {
            return text.to_owned();
        }
        let models = self.state.seats.iter().flat_map(|s| &s.occupants);
        let models: Vec<&str> = models.filter_map(|o| o.model.as_deref()).collect();
        scrub(text, &models)
    }

    /// If the person may see who is who: program, model, folder, cost.
    pub fn may_see_names(&self) -> bool {
        self.is_person() && self.names_are_open()
    }
}
