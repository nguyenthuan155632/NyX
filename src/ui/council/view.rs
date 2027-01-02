//! What a Council shows in a window, as data: everything the surface is drawn
//! from, and what an accessibility tree can be made of. It is made in
//! `src/app/council/shown.rs` when something changed, and not for each frame.

mod panels;
mod parts;

pub use panels::*;
pub use parts::*;

use nyx_council::{BranchId, DecisionId, EvidenceId, Hash, MemId, Mode, Seq, TurnId};

use super::act::{CouncilAct, FieldId, PanelId, To, View};
use super::colors::{Ink, SEATS};
use super::kept::Kept;
use super::threads::{Lane, Shape};
use crate::scene::Rect;
use crate::ui::TabEdit;

/// How much of the seam is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    #[default]
    Rest,
    Compact,
    Open,
    Focused,
}

impl Form {
    /// How wide the seam is between two panes, in points. None: it has the
    /// whole area of the tab.
    pub fn width(self) -> Option<f32> {
        match self {
            Self::Rest => Some(14.0),
            Self::Compact => Some(176.0),
            Self::Open => Some(520.0),
            Self::Focused => None,
        }
    }

    /// What it is in a window this wide, in points: a narrow one has no room
    /// for a surface between two panes.
    pub fn in_window(self, width: f32) -> Self {
        if self == Self::Open && width < 760.0 { Self::Focused } else { self }
    }

    /// If the open surface fits between the panes: each keeps `columns` of its
    /// text. If not it goes over the pane without the keys.
    pub fn fits_between(columns: [usize; 2]) -> bool {
        columns.iter().all(|c| *c >= 60)
    }

    /// ⇧⌘U.
    pub fn next(self) -> Self {
        match self {
            Self::Rest => Self::Compact,
            Self::Compact | Self::Focused => Self::Open,
            Self::Open => Self::Rest,
        }
    }

    /// Esc.
    pub fn back(self) -> Self {
        match self {
            Self::Focused => Self::Open,
            Self::Open => Self::Compact,
            Self::Compact | Self::Rest => Self::Rest,
        }
    }
}

/// The parts of the surface that scroll by themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Plan,
    Talk,
    Point,
    Evidence,
    Panel,
    /// What is said under the head.
    Said,
}

impl Area {
    pub const COUNT: usize = 6;
}

/// How far each part is scrolled, in points from its top. Infinity: at the
/// end, and it stays there when more comes.
pub type Scrolled = [f32; Area::COUNT];

/// What moves now. Each is 1 when it has come to its end, and always with less
/// motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// The surface over the inner edges of the panes.
    pub slide: f32,
    /// A row of `rows` whose threads meet.
    pub meets: Option<(usize, f32)>,
    /// The proposals from their sides to the middle.
    pub reveal: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self { slide: 1.0, meets: None, reveal: 1.0 }
    }
}

impl Motion {
    pub const SLIDE: f32 = 160.0;
    pub const MEETS: f32 = 220.0;
    pub const REVEAL: f32 = 320.0;

    /// How far something has come `ms` after it began, of `of` milliseconds:
    /// fast at first. With less motion it is there at once.
    pub fn at(ms: f32, of: f32, less: bool) -> f32 {
        if less || ms >= of {
            return 1.0;
        }
        1.0 - (1.0 - (ms / of).max(0.0)).powi(3)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CouncilView {
    /// Where it is in this frame, in physical pixels.
    pub at: Rect,
    pub form: Form,
    /// The panes are above each other: at rest the figure lies.
    pub lying: bool,
    pub light: bool,
    pub motion: Motion,
    /// Changed with everything below. A layout is kept by this, the size and
    /// the scale.
    pub revision: u64,
    pub kept: Kept,

    pub head: HeadView,
    pub lanes: Vec<LaneView>,
    pub rows: Vec<RowView>,
    /// The person went into the chosen point: where there is room for one
    /// thing only, that is what is shown.
    pub inside: bool,
    /// The point that is chosen.
    pub topic: Option<TopicView>,
    pub talk: TalkView,
    pub evidence: EvidenceView,
    /// Proposals that were opened and not compared yet.
    pub proposals: Vec<ProposalView>,
    /// What waits for the person, the most pressing first.
    pub needs: Option<NeedCard>,
    /// How many wait beside that.
    pub more: usize,
    /// Lines that are said over everything else: it cannot save, someone has
    /// news, a command failed.
    pub notices: Vec<NoticeView>,
    pub field: Option<FieldView>,
    pub panel: Option<PanelView>,
    pub replay: Option<ReplayView>,
    pub scrolled: Scrolled,
    /// The act of ⌘↩.
    pub main: Option<CouncilAct>,
    /// The field that has the keys, and what ↩ does in it.
    pub writes: Option<(FieldId, Option<CouncilAct>)>,
}

impl CouncilView {
    /// The name of a lane and its colour. In a blind round all have that of
    /// text.
    pub fn who(&self, lane: usize) -> (&str, Ink) {
        let Some(l) = self.lanes.get(lane) else { return ("An agent", Ink::Text) };
        (&l.name, if self.head.blind { Ink::Text } else { Ink::Seat(l.lane.ink) })
    }

    /// If it has the same contents as another, apart from where it is, what
    /// moves and how far it is scrolled, which a kept layout is asked for by
    /// themselves.
    pub fn same(&self, other: &Self) -> bool {
        (&self.head, &self.lanes, &self.rows, self.inside, &self.topic) == (&other.head, &other.lanes, &other.rows, other.inside, &other.topic)
            && (&self.talk, &self.evidence, &self.proposals, &self.needs, self.more) == (&other.talk, &other.evidence, &other.proposals, &other.needs, other.more)
            && (&self.notices, &self.field, &self.panel, &self.replay) == (&other.notices, &other.field, &other.panel, &other.replay)
            && (&self.main, &self.writes) == (&other.main, &other.writes)
    }

    pub fn scrolled(&self, area: Area) -> f32 {
        self.scrolled[area as usize]
    }
}

impl PartialEq for CouncilView {
    fn eq(&self, other: &Self) -> bool {
        (self.revision, self.at, self.form, self.lying, self.light) == (other.revision, other.at, other.form, other.lying, other.light)
            && (self.motion, self.scrolled) == (other.motion, other.scrolled)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadView {
    /// "Sealed", "Open", "Paused", or the time that is looked back to.
    pub word: String,
    pub ink: Ink,
    /// The same in one sentence, with what each does.
    pub line: String,
    /// Nobody sees the work of the others.
    pub sealed: bool,
    /// They work in one folder: that nobody looks rests on the agents.
    pub dotted: bool,
    pub paused: bool,
    pub past: bool,
    /// X and Y instead of names.
    pub blind: bool,
    pub view: View,
    /// What should come out of it.
    pub objective: String,
    pub evidence: usize,
    /// None while there is only the main talk.
    pub branch: Option<BranchBar>,
    /// What the chip and the status line say: "one question for you".
    pub says: String,
    pub needs_you: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BranchBar {
    pub name: String,
    pub main: bool,
    /// The list is open.
    pub open: bool,
    pub all: Vec<BranchRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BranchRow {
    pub id: BranchId,
    pub name: String,
    /// "from What is sent", and how it stands.
    pub from: String,
    pub here: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LaneView {
    pub name: String,
    pub lane: Lane,
    /// "Ready", "Works", "Invited", "Has ended".
    pub state: String,
    /// What it does, from its hooks.
    pub now: Option<String>,
    /// Known by its own word only.
    pub unsure: bool,
    /// It had private advice.
    pub guided: bool,
}

/// What an approval says of a row. Never a shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Approved {
    /// Nothing was ever approved.
    #[default]
    None,
    Yes,
    Changed,
    Waits,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowView {
    pub id: DecisionId,
    pub title: String,
    pub shape: Shape,
    pub sides: [i8; SEATS],
    /// The sign and the word: "= agreed".
    pub words: String,
    pub needs_you: bool,
    pub approved: Approved,
    pub selected: bool,
    /// How many agreed rows are folded into this one; 0 for a row of its own.
    pub folded: usize,
    /// The wording all stand for, or what the person decided.
    pub text: Option<String>,
    /// What each says itself, by lane: its words, and how sure it is.
    pub own: Vec<Option<(String, String)>>,
}
