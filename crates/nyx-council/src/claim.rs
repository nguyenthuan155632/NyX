//! What an agent proposes: short claims, each with its reason.

use serde::{Deserialize, Serialize};

use crate::ids::{ClaimId, none};
use crate::refs::Ref;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimKind {
    Solution,
    Assumption,
    Risk,
    Alternative,
    Question,
    Need,
}

impl ClaimKind {
    /// If it is a point of the plan by itself. A risk or an alternative is one
    /// only when the other agent names it.
    pub fn is_point(self) -> bool {
        !matches!(self, Self::Risk | Self::Alternative)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    /// Given by the coordinator when the envelope opens.
    #[serde(default, skip_serializing_if = "none")]
    pub id: ClaimId,
    pub kind: ClaimKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "none")]
    pub why: String,
    /// What it is about, as a noun or a question: the title of its row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub evidence: Vec<Ref>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub would_change_if: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
}

/// No hours: nobody knows them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Effort {
    pub size: Size,
    #[serde(default)]
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    Small,
    Medium,
    Large,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    /// The number of the objective it was written for.
    #[serde(default)]
    pub objective: u32,
    #[serde(default)]
    pub summary: String,
    pub claims: Vec<Claim>,
    #[serde(default, skip_serializing_if = "none")]
    pub validate: Vec<String>,
    #[serde(default, skip_serializing_if = "none")]
    pub questions: Vec<String>,
}
