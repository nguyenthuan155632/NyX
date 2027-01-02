//! A row of the plan. What it is called is worked out in [`crate::word`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::actor::Actor;
use crate::canon;
use crate::evidence::Watch;
use crate::ids::{BranchId, ClaimId, DecisionId, Hash, SeatId, Seq, TurnId, none};
use crate::refs::Ref;
use crate::stance::{Ruling, Stance};
use crate::task::Check;

/// What a contract is beside its wording: an interface between tasks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contract {
    pub files: Vec<String>,
    /// A type, a schema, a list of messages.
    #[serde(default)]
    pub shape: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<Check>,
}

/// What the author of a third idea has to say of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Idea {
    /// Which objection is met, and how.
    pub meets: String,
    /// What it needs that neither had before. Nothing: then it is a compromise.
    #[serde(default)]
    pub needs: String,
    /// What it costs that neither did.
    #[serde(default)]
    pub costs: String,
}

impl Idea {
    /// Half of each, and nothing that is new. Allowed, and called so.
    pub fn is_compromise(&self) -> bool {
        let needs = self.needs.trim().trim_end_matches('.').to_lowercase();
        needs.is_empty() || needs == "nothing" || needs == "none"
    }
}

/// What is signed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wording {
    pub text: String,
    /// When it counts as met.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub met: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<Contract>,
}

impl Wording {
    pub fn of(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    /// The hash under which it is signed: the title is not in it, nor who
    /// wrote it.
    pub fn hash(&self) -> Hash {
        canon::hash(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    /// For people, from 1.
    pub n: u32,
    #[serde(flatten)]
    pub wording: Wording,
    pub hash: Hash,
    pub by: Actor,
    /// Claims, turns and decisions it was made of.
    #[serde(default, skip_serializing_if = "none")]
    pub parents: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idea: Option<Idea>,
    pub at: Seq,
}

/// Settled before, and it has to be said again that it still holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirm {
    pub why: String,
    pub seats: Vec<SeatId>,
    /// What the person decided only the person confirms.
    pub person: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reopening {
    pub at: Seq,
    pub by: Actor,
    pub why: String,
    #[serde(default, skip_serializing_if = "none")]
    pub refs: Vec<Ref>,
}

/// What two sealed maps together say of a row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Joined {
    /// Agreed once all sign the wording.
    Same,
    Part,
    Disputed {
        /// One of them thinks that they agree.
        #[serde(default, skip_serializing_if = "none")]
        mistaken: bool,
    },
    Only(SeatId),
}

/// The same point with another wording, from a branch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rival {
    pub branch: BranchId,
    pub wording: Wording,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tripwire {
    pub watch: Watch,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tripped: Option<Seq>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub id: DecisionId,
    /// A question or a noun, never an answer.
    pub title: String,
    /// The last one is in force.
    #[serde(default, skip_serializing_if = "none")]
    pub revisions: Vec<Revision>,
    /// All there ever were; each is for one revision.
    #[serde(default, skip_serializing_if = "none")]
    pub stances: Vec<Stance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruling: Option<Ruling>,
    #[serde(default, skip_serializing_if = "none")]
    pub rests_on: Vec<DecisionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<DecisionId>,
    #[serde(default, skip_serializing_if = "none")]
    pub split_into: Vec<DecisionId>,
    #[serde(default, skip_serializing_if = "none")]
    pub reopened: Vec<Reopening>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<Confirm>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shaken: Option<String>,
    /// Put off by the person.
    #[serde(default, skip_serializing_if = "none")]
    pub later: bool,
    /// Stands as a suggestion until someone else takes it up.
    #[serde(default, skip_serializing_if = "none")]
    pub suggested: bool,
    #[serde(default, skip_serializing_if = "none")]
    pub wants_evidence: bool,
    #[serde(default, skip_serializing_if = "none")]
    pub claims: BTreeMap<SeatId, Vec<ClaimId>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joined: Option<Joined>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<TurnId>,
    /// A branch and a decision of it, or a record of the memory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// What it rests on in the branch it came from and that is not here.
    #[serde(default, skip_serializing_if = "none")]
    pub misses: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub rivals: Vec<Rival>,
    /// Who has to answer, if the person named a smaller circle.
    #[serde(default, skip_serializing_if = "none")]
    pub circle: Vec<SeatId>,
    #[serde(default, skip_serializing_if = "none")]
    pub wires: Vec<Tripwire>,
    #[serde(default, skip_serializing_if = "none")]
    pub at: Seq,
}

impl Decision {
    /// The wording in force.
    pub fn now(&self) -> Option<&Revision> {
        self.revisions.last()
    }

    pub fn text(&self) -> &str {
        self.now().map_or("", |r| &r.wording.text)
    }

    pub fn is_contract(&self) -> bool {
        self.id.0.starts_with('c')
    }

    pub fn contract(&self) -> Option<&Contract> {
        self.now()?.wording.contract.as_ref()
    }

    /// What `seat` stands for now: its last word on the wording in force, said
    /// after the last reopening.
    pub fn stance(&self, seat: SeatId) -> Option<&Stance> {
        let now = self.now()?;
        let since = self.reopened.last().map_or(0, |r| r.at);
        let last = self.stances.iter().rev().find(|s| s.seat == seat)?;
        (!last.void && last.revision == now.hash && last.at > since && last.at > now.at)
            .then_some(last)
    }

    /// `d3@2#9f2c41`, as it is named in a message.
    pub fn name(&self) -> String {
        match self.now() {
            Some(r) => format!("{}@{}#{}", self.id, r.n, r.hash.short(6)),
            None => self.id.to_string(),
        }
    }

    /// The files it speaks of.
    pub fn files(&self) -> impl Iterator<Item = &str> {
        self.contract().into_iter().flat_map(|c| c.files.iter().map(String::as_str))
    }
}
