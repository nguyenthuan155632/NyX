//! One operation for one intent: what comes again under the same name changes
//! nothing, and is answered as the first time.

use std::collections::{BTreeMap, VecDeque};

use serde_json::Value;

use crate::act::{Act, Do};
use crate::actor::Actor;
use crate::again::Then;
use crate::canon::hash;
use crate::council::Council;
use crate::event::Event;
use crate::ids::{Hash, OpId, Seq};
use crate::refusal::{Code, Refusal};

/// Answers that are kept whole.
pub const KEPT: usize = 500;

/// The last answers, as they were given. Of an older operation the log says
/// that it was done, and where.
#[derive(Clone, Debug, Default)]
pub struct Answers {
    order: VecDeque<OpId>,
    by_op: BTreeMap<OpId, (Hash, Value)>,
}

impl Answers {
    /// What was asked, to tell if it is the same again.
    pub fn digest(who: &Actor, request: &Value) -> Hash {
        hash(&(who, request))
    }

    pub fn keep(&mut self, op: &OpId, asked: Hash, answer: Value) {
        if self.by_op.insert(op.clone(), (asked, answer)).is_none() {
            self.order.push_back(op.clone());
        }
        while self.order.len() > KEPT {
            if let Some(old) = self.order.pop_front() {
                self.by_op.remove(&old);
            }
        }
    }

    /// The answer of then, or that this is something else. A refusal stays one:
    /// a new intent needs a new name.
    pub fn get(&self, op: &OpId, asked: &Hash) -> Option<Result<Value, Refusal>> {
        let (before, answer) = self.by_op.get(op)?;
        if before != asked {
            return Some(Err(conflict()));
        }
        let mut answer = answer.clone();
        if let Value::Object(map) = &mut answer {
            map.insert("again".into(), true.into());
        }
        Some(Ok(answer))
    }
}

pub(crate) fn conflict() -> Refusal {
    Refusal::new(
        Code::OpConflict,
        "This `op` was used for something else. Use a new one for each intent.",
    )
}

impl Council {
    /// Where an operation stands in the log. Known as long as the Council is.
    pub fn done(&self, op: &OpId) -> Option<Seq> {
        self.ops.get(op).copied()
    }

    /// If `act` is what was done under its name before. Worked out from the
    /// events of then, so it holds after a restart as well.
    pub(crate) fn is_again(&self, seq: Seq, who: &Actor, act: &Act) -> bool {
        // What is before a snapshot and not read yet can only be believed.
        let Some(first) = self.log.get(seq) else {
            return true;
        };
        let op = &first.op;
        let all: Vec<&Event> =
            (seq..).map_while(|n| self.log.get(n)).take_while(|e| e.op == *op).collect();
        // What came of it by rule, or in other branches, is not what was said.
        let forks = matches!(act.what, Do::Fork { .. });
        let own = |e: &&Event| {
            e.by.as_seat() == who.as_seat()
                && e.by.is_person() == who.is_person()
                && (forks || e.branch == act.branch)
        };
        let own: Vec<&Event> = all.into_iter().filter(own).collect();
        Then { council: self, branch: &act.branch, seq, events: &own }.was(&act.what)
    }
}
