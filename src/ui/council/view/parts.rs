//! What is in the views: points, words, evidence, cards, and the field.

use nyx_council::{BranchId, DecisionId, EvidenceId, TurnId};

use super::super::act::{CouncilAct, FieldId, To};
use super::super::colors::Ink;
use crate::ui::TabEdit;

/// A point in full.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TopicView {
    pub id: DecisionId,
    pub title: String,
    /// "<> disputed · revision 2".
    pub words: String,
    /// Why it is not settled: what it rests on is open, the two maps differ.
    pub warns: Vec<String>,
    /// What rests on it.
    pub below: Vec<String>,
    pub wording: Option<String>,
    pub stances: Vec<StanceView>,
    pub history: Vec<Step>,
    pub experiment: Option<ExperimentView>,
    /// Evidence, and where it was said first.
    pub links: Vec<(String, CouncilAct)>,
    pub turns: Vec<TurnView>,
    /// Older turns that are not in `turns`.
    pub older: usize,
    /// The field for the person's own words is open.
    pub own: Option<FieldView>,
    pub deadlock: Option<DeadlockView>,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StanceView {
    pub lane: usize,
    pub words: String,
    pub quiet: bool,
    /// Why, or the concern that it keeps.
    pub why: Option<String>,
    /// As it says itself.
    pub confidence: String,
    /// "backed", "backed twice": what NyX saw.
    pub backed: &'static str,
}

/// One change on the way to how a point stands now.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// None: of the whole point.
    pub lane: Option<usize>,
    pub words: String,
    /// Why, and if it gave a reason.
    pub why: Option<(String, bool)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExperimentView {
    /// "Runs", "Both read it".
    pub state: String,
    pub claim: String,
    pub holds_if: String,
    pub fails_if: String,
    pub where_: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeadlockView {
    pub agreed: Vec<String>,
    /// The lane, its position, and what would change its mind.
    pub positions: Vec<(usize, String, String)>,
    /// With their numbers, from 1.
    pub ways: Vec<Button>,
    pub waits: String,
}

/// Who said something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum By {
    Lane(usize),
    You,
    /// The person to one lane only.
    Whisper(usize),
    /// A lane to the person only.
    Asks(usize),
    #[default]
    Nyx,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnView {
    pub id: TurnId,
    pub by: By,
    /// Who spoke before is the same: the name is left out.
    pub same: bool,
    /// "counters", "asks".
    pub kind: &'static str,
    pub text: String,
    pub idea: bool,
    /// After private advice.
    pub guided: bool,
    /// Not its own opinion.
    pub assigned: bool,
    /// The person has not seen it yet.
    pub new: bool,
    /// Beyond eight lines it is folded.
    pub open: bool,
    pub selected: bool,
    /// What it answers, in short.
    pub quote: Option<String>,
    pub links: Vec<(String, CouncilAct)>,
    /// A branch that began here.
    pub branch: Option<(String, BranchId)>,
    pub buttons: Vec<Button>,
    /// The field for the name of a new branch.
    pub fork: Option<FieldView>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TalkView {
    pub turns: Vec<TurnView>,
    pub older: usize,
    /// Who is at work, by lane, and with what.
    pub now: Vec<(usize, String)>,
    /// A question that is sealed: by lane, if its answer is in.
    pub sealed: Option<Vec<(usize, bool)>>,
    /// It rests: they have said what they had.
    pub rests: bool,
    /// Turns that came while the person read further up.
    pub new: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EvidenceView {
    pub pieces: Vec<PieceView>,
    /// Experiments that are not over.
    pub running: Vec<ExperimentView>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PieceView {
    pub id: EvidenceId,
    /// The result as a sentence.
    pub title: String,
    pub by: By,
    /// "NyX saw the command end.", "Only told.", "Run once."
    pub seen: String,
    pub told: bool,
    pub shows: String,
    pub command: Option<String>,
    /// The first lines of the output.
    pub head: String,
    /// Lines that are not shown.
    pub rest: usize,
    pub touches: Vec<(String, CouncilAct)>,
    /// Whose mind it changed, and on what.
    pub changed: Vec<(usize, String)>,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProposalView {
    pub lane: usize,
    pub summary: String,
    pub claims: Vec<(String, String)>,
    /// "new session", "after private advice".
    pub knew: String,
}

/// What only the person can do now.
#[derive(Clone, Debug, PartialEq)]
pub struct NeedCard {
    pub text: String,
    /// It holds something up: orange.
    pub urgent: bool,
    /// At most two.
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoticeView {
    pub ink: Ink,
    pub text: String,
    /// A sentence the person can send to an agent.
    pub sentence: Option<String>,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    pub text: String,
    pub keys: &'static str,
    /// The main one.
    pub go: bool,
    /// It can be seen and does nothing now.
    pub off: bool,
    pub act: CouncilAct,
}

impl Button {
    pub fn new(text: impl Into<String>, act: CouncilAct) -> Self {
        Self { text: text.into(), keys: "", go: false, off: false, act }
    }

    pub fn keys(self, keys: &'static str) -> Self {
        Self { keys, ..self }
    }

    pub fn go(self) -> Self {
        Self { go: true, ..self }
    }

    pub fn off(self, off: bool) -> Self {
        Self { off, ..self }
    }
}

/// How the field looks: by who gets what is written.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldView {
    pub id: FieldId,
    pub edit: TabEdit,
    /// It has the keys.
    pub keys: bool,
    pub hint: String,
    /// The button at its end.
    pub send: Button,
    pub to: To,
    /// Who can get it; empty for a field that is not for talk.
    pub receivers: Vec<(String, Ink, To)>,
    /// Who is not told, or what happens by it.
    pub warns: Option<(String, Ink)>,
    /// "on What is sent".
    pub on: Option<String>,
}

impl FieldView {
    pub fn new(id: FieldId, edit: TabEdit, keys: bool, hint: &str, send: Button) -> Self {
        Self { id, edit, keys, hint: hint.to_owned(), send, to: To::All, receivers: Vec::new(), warns: None, on: None }
    }
}
