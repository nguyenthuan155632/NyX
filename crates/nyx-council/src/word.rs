//! What a decision is called. Worked out from who signed which wording and
//! what the person decided; none of these is stored, and none changes another.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::decision::{Decision, Joined};
use crate::envelope::Asked;
use crate::ids::{DecisionId, SeatId};
use crate::state::State;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Word {
    /// It stands under another one now.
    Replaced,
    /// A test on which it rests has failed.
    Shaken,
    /// Put off by the person.
    Later,
    Rejected,
    /// It was settled, and something under it changed.
    ToConfirm {
        person: bool,
    },
    /// Decided by the person. Who objects is named, and who has no view.
    Yours {
        over: Vec<SeatId>,
        abstains: Vec<SeatId>,
    },
    /// All who have to answer stand for this wording.
    Agreed {
        concerns: u32,
    },
    Disputed,
    Reopened,
    /// Some stand for it and the rest has no view: that is no agreement.
    Abstains(Vec<SeatId>),
    HasToSign(Vec<SeatId>),
    /// It was split, and not all of it is settled.
    InPart,
    Only(SeatId),
    Open,
}

impl Word {
    /// If nothing more has to be said about it.
    pub fn is_settled(&self) -> bool {
        matches!(self, Self::Replaced | Self::Yours { .. } | Self::Agreed { .. })
    }

    /// The sign that stands for it where there is no colour.
    pub fn sign(&self) -> &'static str {
        match self {
            Self::Agreed { concerns: 0 } => "=",
            Self::Agreed { .. } => "=!",
            Self::ToConfirm { .. } | Self::InPart | Self::Abstains(_) | Self::HasToSign(_) => "~",
            Self::Disputed | Self::Reopened => "<>",
            Self::Only(SeatId::A) => "<",
            Self::Only(_) => ">",
            Self::Open => "?",
            Self::Yours { .. } => "+",
            Self::Later => "-",
            Self::Shaken => "!",
            Self::Replaced | Self::Rejected => "x",
        }
    }

    /// The word beside the sign, with the seats called as `name` says.
    pub fn say(&self, name: impl Fn(SeatId) -> String) -> String {
        let list =
            |seats: &[SeatId]| seats.iter().map(|s| name(*s)).collect::<Vec<_>>().join(" and ");
        match self {
            Self::Agreed { concerns: 0 } => "agreed".into(),
            Self::Agreed { concerns: 1 } => "agreed, 1 concern".into(),
            Self::Agreed { concerns } => format!("agreed, {concerns} concerns"),
            Self::ToConfirm { person: true } => "you have to confirm".into(),
            Self::ToConfirm { person: false } => "to be confirmed".into(),
            Self::InPart => "in part".into(),
            Self::Abstains(who) => format!("{} abstains", list(who)),
            Self::HasToSign(who) => format!("{} has to sign", list(who)),
            Self::Disputed => "disputed".into(),
            Self::Reopened => "reopened".into(),
            Self::Only(who) => format!("only {}", name(*who)),
            Self::Open => "open".into(),
            Self::Yours { over, .. } if !over.is_empty() => {
                format!("yours, {} objects", list(over))
            }
            Self::Yours { abstains, .. } if !abstains.is_empty() => {
                format!("yours, {} abstains", list(abstains))
            }
            Self::Yours { .. } => "yours".into(),
            Self::Later => "later".into(),
            Self::Shaken => "shaken".into(),
            Self::Rejected => "rejected".into(),
            Self::Replaced => "replaced".into(),
        }
    }
}

/// What the head of an approval counts, in this order. An abstention is never
/// counted as agreement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub agreed: u32,
    pub with_concern: u32,
    pub by_you: u32,
    pub over_an_objection: u32,
    pub to_confirm: u32,
    pub later: u32,
    pub open: u32,
}

/// What an open decision waits for, beside signatures.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Waits {
    Evidence,
    Experiment,
    Person,
}

impl State {
    /// Who has to answer for a decision: the circle that the person named, or
    /// everyone. Who left is asked nothing more, but what it agreed to stays.
    pub fn asked_of(&self, d: &Decision) -> Vec<SeatId> {
        let circle = self.circle(d);
        circle
            .into_iter()
            .filter(|s| {
                self.seat(*s).is_some_and(|s| s.is_member())
                    || d.stance(*s).is_some_and(|x| x.say.is_yes())
            })
            .collect()
    }

    fn circle(&self, d: &Decision) -> Vec<SeatId> {
        if d.circle.is_empty() {
            self.seats.iter().map(|s| s.id).collect()
        } else {
            d.circle.clone()
        }
    }

    pub fn word(&self, d: &Decision) -> Word {
        if d.replaced_by.is_some() {
            return Word::Replaced;
        }
        if !d.split_into.is_empty() {
            return self.parts_word(d);
        }
        if d.shaken.is_some() {
            return Word::Shaken;
        }
        if d.later {
            return Word::Later;
        }
        let asked = self.asked_of(d);
        let stands: Vec<_> = asked.iter().filter_map(|s| d.stance(*s)).collect();
        let who = |is: fn(&crate::stance::Say) -> bool| -> Vec<SeatId> {
            stands.iter().filter(|s| is(&s.say)).map(|s| s.seat).collect()
        };
        let yes = who(|s| s.is_yes());
        let over = who(|s| s.is_no());
        let abstains = who(|s| matches!(s, crate::stance::Say::Abstain));
        let concerns = stands.iter().filter(|s| s.say.concern().is_some()).count() as u32;
        // One alone agrees with nobody, unless the person said that it is
        // enough.
        let all = yes.len() == asked.len() && yes.len() >= self.circle(d).len().min(2);
        // A point without a wording can only be refused.
        let ruling = d.ruling.as_ref().filter(|r| d.now().map_or(!r.yes, |n| n.hash == r.revision));
        if ruling.is_some_and(|r| !r.yes) {
            return Word::Rejected;
        }
        if let Some(confirm) = &d.confirm
            && (confirm.person || over.is_empty())
        {
            return Word::ToConfirm { person: confirm.person };
        }
        if ruling.is_some() {
            return if all && over.is_empty() {
                Word::Agreed { concerns }
            } else {
                Word::Yours { over, abstains }
            };
        }
        if !d.rivals.is_empty() {
            return Word::Disputed;
        }
        if all && !yes.is_empty() {
            return Word::Agreed { concerns };
        }
        if !over.is_empty() {
            return Word::Disputed;
        }
        if d.reopened.last().is_some_and(|r| d.now().is_none_or(|n| r.at > n.at)) {
            return Word::Reopened;
        }
        if !stands.is_empty() && abstains.len() == asked.len() {
            return Word::Open;
        }
        if !yes.is_empty() && yes.len() + abstains.len() == asked.len() {
            return Word::Abstains(abstains);
        }
        if !yes.is_empty() {
            return Word::HasToSign(asked.into_iter().filter(|s| d.stance(*s).is_none()).collect());
        }
        match &d.joined {
            Some(Joined::Disputed { .. }) => Word::Disputed,
            Some(Joined::Part) => Word::InPart,
            Some(Joined::Only(seat)) => Word::Only(*seat),
            _ if d.claims.len() > 1 && d.joined.is_none() => Word::Disputed,
            _ => match d.claims.keys().next() {
                Some(seat) if d.claims.len() == 1 => Word::Only(*seat),
                _ => Word::Open,
            },
        }
    }

    /// How the points of the plan stand, each counted once.
    pub fn tally(&self) -> Tally {
        let mut all = Tally::default();
        for d in self.decisions.iter().filter(|d| self.is_in_plan(d)) {
            *match self.word(d) {
                Word::Agreed { concerns: 0 } => &mut all.agreed,
                Word::Agreed { .. } => &mut all.with_concern,
                Word::Yours { over, .. } if !over.is_empty() => &mut all.over_an_objection,
                Word::Yours { .. } => &mut all.by_you,
                Word::ToConfirm { .. } => &mut all.to_confirm,
                Word::Later => &mut all.later,
                _ => &mut all.open,
            } += 1;
        }
        all
    }

    fn parts_word(&self, d: &Decision) -> Word {
        let mut seen = BTreeSet::from([d.id.clone()]);
        if self.all_settled(&d.split_into, &mut seen) {
            Word::Agreed { concerns: 0 }
        } else {
            Word::InPart
        }
    }

    fn all_settled(&self, parts: &[DecisionId], seen: &mut BTreeSet<DecisionId>) -> bool {
        parts.iter().all(|id| {
            let Some(part) = self.decision(id) else {
                return true;
            };
            if !seen.insert(id.clone()) {
                return true;
            }
            if part.split_into.is_empty() {
                let word = self.word(part);
                word.is_settled() || word == Word::Rejected
            } else {
                self.all_settled(&part.split_into, seen)
            }
        })
    }

    pub fn is_settled(&self, id: &DecisionId) -> bool {
        self.decision(id).is_some_and(|d| self.word(d).is_settled())
    }

    /// If it is a row of the plan. Replaced and rejected ones stay in the
    /// history; a suggestion is none before someone else took it up.
    pub fn is_in_plan(&self, d: &Decision) -> bool {
        !d.suggested
            && d.replaced_by.is_none()
            && d.split_into.is_empty()
            && self.word(d) != Word::Rejected
    }

    pub fn waits_for(&self, d: &Decision) -> Vec<Waits> {
        let mut out = Vec::new();
        if d.wants_evidence {
            out.push(Waits::Evidence);
        }
        if self.experiments.iter().any(|x| x.about == d.id && !x.is_over()) {
            out.push(Waits::Experiment);
        }
        let asked = |asks| self.waiting(asks).is_some_and(|e| e.about.as_ref() == Some(&d.id));
        if self.topic(&d.id).ended.is_some()
            && !asked(Asked::Position)
            && !self.word(d).is_settled()
        {
            out.push(Waits::Person);
        }
        out
    }
}
