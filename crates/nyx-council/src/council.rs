//! A Council: its branches, and what is of all of them at once.

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::act::Start;
use crate::branch::Branch;
use crate::envelope::{Answer, Envelope};
use crate::event::{Body, Event};
use crate::ids::{BranchId, CouncilId, Hash, OpId, SeatId, Seq, none};
use crate::limits::{Wakes, Worked};
use crate::log::{Log, Unread};
use crate::past::Past;
use crate::state::State;

/// How many of each there were, over all branches: no two of them ever give
/// the same name to different things.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub decisions: u32,
    pub contracts: u32,
    pub tasks: u32,
    pub evidence: u32,
    pub experiments: u32,
    pub envelopes: u32,
    pub notes: u32,
    pub waits: u32,
    pub branches: u32,
    /// By topic; `m` is the open talk.
    pub turns: BTreeMap<String, u32>,
}

/// What belongs to the whole Council. Consent to wake, its limit, each wake
/// that was used and a pause count in every branch, wherever they were written,
/// also in one that was made from the past.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    pub id: CouncilId,
    /// What was chosen before it began. None: it did not begin yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Box<Start>>,
    pub seq: Seq,
    /// Every operation there ever was, and where it stands in the log.
    pub ops: BTreeMap<OpId, Seq>,
    pub branches: Vec<Branch>,
    pub wakes: Wakes,
    #[serde(default, skip_serializing_if = "none")]
    pub paused: bool,
    /// It was paused by a stop of NyX.
    #[serde(default, skip_serializing_if = "none")]
    pub interrupted: bool,
    #[serde(default, skip_serializing_if = "none")]
    pub closed: bool,
    pub worked: Worked,
    pub counts: Counts,
    /// The log was not whole. Nothing more is taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broken: Option<String>,
    #[serde(with = "shared")]
    pub(crate) states: BTreeMap<BranchId, Arc<State>>,
}

impl Head {
    pub fn branch(&self, id: &BranchId) -> Option<&Branch> {
        self.branches.iter().find(|b| b.id == *id)
    }

    pub fn state(&self, branch: &BranchId) -> Option<&State> {
        self.states.get(branch).map(AsRef::as_ref)
    }

    /// If each branch has its state, and came from one before it.
    fn is_whole(&self) -> bool {
        let mut known: Vec<&BranchId> = Vec::new();
        let each = self.branches.iter().all(|b| {
            let fits = match known.is_empty() {
                true => b.id.is_main(),
                false => !known.contains(&&b.id) && known.contains(&&b.parent),
            };
            known.push(&b.id);
            fits && self.states.contains_key(&b.id)
        });
        each && !known.is_empty() && known.len() == self.states.len()
    }

    /// Branches in which `seat` has the same session as in `branch`. What
    /// happens to a session happens in all of them.
    pub(crate) fn sharing(&self, branch: &BranchId, seat: SeatId) -> Vec<BranchId> {
        let root = |from: &BranchId| {
            let mut at = from.clone();
            while let Some(b) = self.branch(&at).filter(|b| !b.id.is_main() && b.who.shares(seat)) {
                at = b.parent.clone();
            }
            at
        };
        let mine = root(branch);
        self.branches.iter().filter(|b| root(&b.id) == mine).map(|b| b.id.clone()).collect()
    }
}

/// A Council as it is now. Its log is the truth; all else is worked out.
#[derive(Clone, Debug)]
pub struct Council {
    pub(crate) head: Head,
    pub(crate) log: Arc<Log>,
    /// The words of closed envelopes, by their hash. In no event, no state and
    /// no comparison of states.
    pub(crate) kept_apart: Arc<BTreeMap<Hash, Answer>>,
    /// Where only the state of some branches is wanted: which. Each branch from
    /// the past is read again from the start, and so would be all those before
    /// it, each time.
    pub(crate) only: Option<Vec<BranchId>>,
}

impl Deref for Council {
    type Target = Head;

    fn deref(&self) -> &Head {
        &self.head
    }
}

impl Default for Council {
    fn default() -> Self {
        Self {
            head: Head {
                id: CouncilId::default(),
                start: None,
                seq: 0,
                ops: BTreeMap::new(),
                branches: vec![Branch::main()],
                wakes: Wakes::default(),
                paused: false,
                interrupted: false,
                closed: false,
                worked: Worked::default(),
                counts: Counts::default(),
                broken: None,
                states: BTreeMap::from([(BranchId::main(), Arc::new(State::default()))]),
            },
            log: Arc::default(),
            kept_apart: Arc::default(),
            only: None,
        }
    }
}

impl Council {
    /// One that did not begin yet: it takes only
    /// [`Do::Create`](crate::Do::Create).
    pub fn new() -> Self {
        Self::default()
    }

    /// The fold over a whole log.
    pub fn of(log: &Log) -> Self {
        let mut council = Self::new();
        log.events().for_each(|event| council.apply(event));
        council
    }

    /// The main talk.
    pub fn main(&self) -> &State {
        // It is there from the start, and nothing takes a branch away.
        &self.head.states[&BranchId::main()]
    }

    /// If the words of an answer in a closed envelope are not there any more.
    pub fn is_lost(&self, e: &Envelope) -> bool {
        e.is_closed() && e.sealed.values().any(|s| !self.kept_apart.contains_key(&s.hash))
    }

    pub fn log(&self) -> &Log {
        &self.log
    }

    /// The words of an envelope, which were written to a file of their own
    /// before the event that names them. Also for each such file at opening.
    pub fn hold(&mut self, answer: Answer) {
        Arc::make_mut(&mut self.kept_apart).insert(answer.hash(), answer);
    }

    /// One event that happened. It believes the log: there is no rule in here.
    /// An event that was applied already changes nothing.
    pub fn apply(&mut self, event: &Event) {
        if event.seq <= self.seq || self.broken.is_some() {
            return;
        }
        let begins = matches!(event.body, Body::Created { .. });
        if Some(event.seq) != self.seq.checked_add(1) || begins != (event.seq == 1) {
            self.head.broken = Some(format!("event {} does not follow {}", event.seq, self.seq));
            return;
        }
        if !self.head.states.contains_key(&event.branch) {
            self.head.broken = Some(format!("event {} is in no branch", event.seq));
            return;
        }
        if let Body::Forked { fork } = &event.body {
            let new = !fork.id.as_str().is_empty() && self.branch(&fork.id).is_none();
            if !new || self.branch(&fork.parent).is_none() || fork.at >= event.seq {
                self.head.broken = Some(format!("branch {} came from nowhere", fork.id));
                return;
            }
            if fork.at + 1 < event.seq && !self.log.is_whole() {
                // Not guessed at: whoever reads gives it the events, or begins anew.
                self.head.broken = Some(format!("branch {} needs the events before", fork.id));
                return;
            }
        }
        crate::apply::event(self, event);
        Arc::make_mut(&mut self.log).push(event.clone());
    }

    /// As it was after event `seq`. The past of a branch before it began is
    /// that of its parent.
    pub fn at(log: &Log, branch: BranchId, seq: Seq) -> Past {
        Past::at(log, branch, seq)
    }

    /// What is written now and then, so that not the whole log has to be read
    /// at the next start. It can be thrown away at any time.
    pub fn snapshot(&self) -> String {
        serde_json::to_string(&self.head).unwrap_or_default()
    }

    /// Reads [`snapshot`](Self::snapshot), to go on with the events after it.
    /// A branch from before it needs [`remember`](Self::remember) first.
    pub fn restore(snapshot: &str) -> Result<Self, Unread> {
        let head: Head =
            serde_json::from_str(snapshot).map_err(|e| Unread::Broken(e.to_string()))?;
        if !head.is_whole() {
            return Err(Unread::Broken("a branch is missing".to_owned()));
        }
        let log = Arc::new(Log::after(head.seq));
        Ok(Self { head, log, ..Self::default() })
    }

    /// The events before a snapshot, which may be read later and elsewhere.
    pub fn remember(&mut self, earlier: Log) {
        Arc::make_mut(&mut self.log).put_before(earlier);
    }
}

mod shared {
    use super::*;
    use serde::{Deserializer, Serializer, ser::SerializeMap};

    pub fn serialize<S: Serializer>(
        all: &BTreeMap<BranchId, Arc<State>>,
        to: S,
    ) -> Result<S::Ok, S::Error> {
        let mut map = to.serialize_map(Some(all.len()))?;
        for (id, state) in all {
            map.serialize_entry(id, state.as_ref())?;
        }
        map.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<BTreeMap<BranchId, Arc<State>>, D::Error> {
        let plain = BTreeMap::<BranchId, State>::deserialize(from)?;
        Ok(plain.into_iter().map(|(id, state)| (id, Arc::new(state))).collect())
    }
}
