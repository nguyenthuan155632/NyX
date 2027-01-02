//! What is in the panels that take the place of the views.

use nyx_council::{Hash, MemId, Mode, Seq};

use super::super::act::{Grant, PanelId};
use super::super::colors::Ink;
use super::{Button, FieldView};

#[derive(Clone, Debug, PartialEq)]
pub enum PanelView {
    Start(StartView),
    Objective { field: FieldView, approved: bool },
    Approve(ApproveView),
    Compare(CompareView),
    Memory(MemoryView),
    Recovered(RecoveredView),
    Keys,
}

impl PanelView {
    pub fn id(&self) -> PanelId {
        match self {
            Self::Start(_) => PanelId::Start,
            Self::Objective { .. } => PanelId::Objective,
            Self::Approve(_) => PanelId::Approve,
            Self::Compare(_) => PanelId::Compare,
            Self::Memory(_) => PanelId::Memory,
            Self::Recovered(_) => PanelId::Recovered,
            Self::Keys => PanelId::Keys,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartView {
    pub objective: FieldView,
    pub mode: Mode,
    pub seats: Vec<StartSeat>,
    /// Where each works.
    pub folder: String,
    pub wake: bool,
    pub limit: FieldView,
    pub commits: bool,
    pub shared: bool,
    /// After the start: each line says how far it is.
    pub starting: bool,
    /// Why it cannot start, or what is missing.
    pub wrong: Option<String>,
    pub ready: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartSeat {
    pub name: String,
    pub ink: Ink,
    pub chosen: bool,
    /// It is in another Council.
    pub taken: bool,
    /// "Opus 5.6, has talked for 41 min", or "starts", "asked to join", "here".
    pub about: String,
    /// Its session takes all changes without asking.
    pub accepts_all: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApproveView {
    /// "plan 3 · 7be2".
    pub name: String,
    pub id: Hash,
    pub state: ApproveState,
    /// How many, of what, and if it is a warning.
    pub counts: Vec<(u32, &'static str, bool)>,
    /// Objections and concerns that stay: the lane, its words, what becomes of
    /// it, and if it is an objection.
    pub keeps: Vec<(usize, String, String, bool)>,
    /// The name of the approval before.
    pub before: Option<String>,
    /// What changed since: its name, the old words and the new ones.
    pub changed: Vec<(String, Option<String>, Option<String>)>,
    pub waits: Vec<String>,
    /// Nothing of the old approval holds.
    pub nothing_holds: bool,
    /// The lane, the title and the files.
    pub tasks: Vec<(Option<usize>, String, String)>,
    /// Each command, and if it is new.
    pub checks: Vec<(String, bool)>,
    /// "Nobody has tried to break this plan."
    pub challenge: Option<String>,
    pub target: String,
    /// The reason of a no is being written.
    pub why: Option<FieldView>,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ApproveState {
    /// Something is open.
    #[default]
    NotReady,
    Ready,
    Approved,
    /// A part is another one than what was approved.
    Changed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompareView {
    /// Two moments, and not two branches.
    pub moments: bool,
    pub same: usize,
    /// The name of each side and what only it has.
    pub sides: [(String, Vec<DifferView>); 2],
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DifferView {
    pub title: String,
    pub words: String,
    pub text: String,
    pub take: Option<Button>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemoryView {
    pub find: FieldView,
    /// Who may read it: what it is, if it is ticked.
    pub grants: Vec<(String, bool, Grant)>,
    /// What follows from that, for each agent.
    pub may: String,
    pub found: Vec<MemoryItem>,
    /// "The file is damaged from line 40. What is before it is shown."
    pub damaged: Option<String>,
    /// The agents think alone now, and do not see it.
    pub alone: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryItem {
    pub id: MemId,
    pub title: String,
    /// "12 Dec · found by polling".
    pub about: String,
    pub why: String,
    pub open: bool,
    pub wording: String,
    pub also: Vec<String>,
    pub objections: Vec<String>,
    pub evidence: String,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecoveredView {
    /// "9 points, 21 turns, 1 approval".
    pub kept: String,
    /// The lane, how it is, and the ways to bring it back.
    pub seats: Vec<(usize, String, Vec<Button>)>,
    /// What is not sure, such as a damaged end of the log.
    pub warns: Option<String>,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayView {
    pub last: Seq,
    pub at: Seq,
    /// Moments that mattered, and the lane whose mind changed.
    pub marks: Vec<(Seq, Option<usize>)>,
    /// From here on the log cannot be read.
    pub damaged: Option<Seq>,
    /// "10:14 Reveal".
    pub words: String,
    /// "2 new since you look back".
    pub new: usize,
    pub buttons: Vec<Button>,
}
