//! What waits for a seat. An item is available, delivered, acknowledged, and
//! completed or cancelled; asking never marks anything as read.

use serde::{Deserialize, Serialize};

use crate::ids::{
    DecisionId, EnvelopeId, EvidenceId, ExperimentId, ItemId, Millis, NoteId, PageId, SeatId, Seq,
    TaskId, TurnId, none,
};

/// Most items of a page.
pub const PAGE: usize = 12;
/// Most characters of a page.
pub const PAGE_CHARS: usize = 16_000;
/// Ids that are named beside a page.
pub const STILL: usize = 12;
/// So many open ones, and the agent is told to settle some first.
pub const MANY: usize = 20;
/// Finished items that are kept to be read again.
const KEPT: usize = 200;

/// The first three are due. What only has to be read wakes nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Need {
    Answer,
    Sign,
    Do,
    Read,
}

impl Need {
    pub fn is_due(self) -> bool {
        self != Self::Read
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    /// The event is written.
    #[default]
    Available,
    /// NyX gave the page to the client, whole. Not that the model has it.
    Delivered,
    /// The agent sent back the `ack` of the page: it was in its context.
    Acknowledged,
    Completed,
    Cancelled,
}

impl ItemState {
    pub fn is_over(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }

    fn is_new(self) -> bool {
        matches!(self, Self::Available | Self::Delivered)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelWhy {
    Superseded,
    Decided,
    Closed,
    BranchArchived,
    /// Someone else did it, or it is not asked any more.
    NotNeeded,
}

/// What it is about. The words are taken from the state when a page is made,
/// through [`Visible`](crate::Visible), and are never in here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Turn(TurnId),
    Note(NoteId),
    Shared(NoteId),
    Asked(EnvelopeId),
    Opened(EnvelopeId),
    /// A wording to sign, or to know.
    Wording(DecisionId),
    /// It was settled, and has to be said again.
    Confirm(DecisionId),
    /// A point without a wording.
    Point(DecisionId),
    Stood {
        decision: DecisionId,
        seat: SeatId,
    },
    Settled(DecisionId),
    Ruled(DecisionId),
    Later(DecisionId),
    Reopened(DecisionId),
    Shaken(DecisionId),
    Linked(DecisionId),
    Ended(DecisionId),
    Frozen(Option<DecisionId>),
    Objective,
    Evidence(EvidenceId),
    Experiment(ExperimentId),
    Task(TaskId),
    TaskDone(TaskId),
    Held(TaskId),
    Strayed(TaskId),
    Conflict(TaskId),
    Checks,
    Review {
        review: String,
        task: TaskId,
    },
    Repair {
        review: String,
        task: TaskId,
    },
    Approved,
    Target,
    Gone(SeatId),
    Back(SeatId),
    Cancelled {
        items: Vec<ItemId>,
        why: CancelWhy,
    },
}

impl What {
    pub fn turn(&self) -> Option<&TurnId> {
        match self {
            Self::Turn(id) => Some(id),
            _ => None,
        }
    }

    pub fn decision(&self) -> Option<&DecisionId> {
        match self {
            Self::Wording(d)
            | Self::Confirm(d)
            | Self::Point(d)
            | Self::Stood { decision: d, .. }
            | Self::Settled(d)
            | Self::Ruled(d)
            | Self::Later(d)
            | Self::Reopened(d)
            | Self::Shaken(d)
            | Self::Linked(d)
            | Self::Ended(d) => Some(d),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: ItemId,
    pub need: Need,
    pub what: What,
    /// For the session that is known.
    #[serde(default, skip_serializing_if = "none")]
    pub state: ItemState,
    /// For one that is known by its own word only. It has pages of its own, and
    /// takes nothing away from the other.
    #[serde(default, skip_serializing_if = "none")]
    pub typed: ItemState,
    /// Only for who is known.
    #[serde(default, skip_serializing_if = "none")]
    pub private: bool,
    /// Older ones that this one stands for.
    #[serde(default, skip_serializing_if = "none")]
    pub covers: Vec<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<CancelWhy>,
    /// A turn that waits behind another one: until that is answered it is only
    /// to be read.
    #[serde(default, skip_serializing_if = "none")]
    pub behind: bool,
    /// The event by which it came to the front.
    #[serde(default, skip_serializing_if = "none")]
    pub turned: Seq,
    #[serde(default, skip_serializing_if = "none")]
    pub at: Millis,
}

impl Item {
    pub fn new(id: ItemId, need: Need, what: What) -> Self {
        Self {
            id,
            need,
            what,
            state: ItemState::Available,
            typed: ItemState::Available,
            private: false,
            covers: Vec::new(),
            why: None,
            behind: false,
            turned: 0,
            at: 0,
        }
    }

    pub fn state(&self, typed: bool) -> ItemState {
        if typed { self.typed } else { self.state }
    }

    /// What it asks for now.
    pub fn asks(&self) -> Need {
        if self.behind { Need::Read } else { self.need }
    }

    /// If it waits for an answer now.
    pub fn is_due(&self) -> bool {
        self.asks().is_due() && !self.state.is_over()
    }

    /// The same, or it will when its turn comes.
    pub fn is_open(&self) -> bool {
        self.need.is_due() && !self.state.is_over()
    }

    fn lane(&mut self, typed: bool) -> &mut ItemState {
        if typed { &mut self.typed } else { &mut self.state }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub id: PageId,
    pub items: Vec<ItemId>,
    /// How often it was given.
    pub asked: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inbox {
    #[serde(default, skip_serializing_if = "none")]
    pub items: Vec<Item>,
    /// The page that was given and not acknowledged yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Page>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed: Option<Page>,
}

/// What stands beside a page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    /// New ones that are not in it.
    pub more: usize,
    /// The oldest that were seen and still wait for an answer.
    pub still: Vec<ItemId>,
    /// All that wait for an answer.
    pub due: usize,
}

impl Inbox {
    pub fn item(&self, id: &ItemId) -> Option<&Item> {
        self.items.iter().find(|i| i.id == *id)
    }

    pub fn page(&self, typed: bool) -> Option<&Page> {
        if typed { self.typed.as_ref() } else { self.open.as_ref() }
    }

    /// If a page still has something in it that is not answered and not taken
    /// back.
    pub fn is_live(&self, page: &Page, typed: bool) -> bool {
        page.items.iter().any(|id| self.item(id).is_some_and(|i| !i.state(typed).is_over()))
    }

    /// What the next page has: what is due first, oldest first, and a quarter
    /// of the places for what only has to be read, so that neither keeps the
    /// other away. `size` is how many characters an item takes. The oldest of
    /// all is always there: else large ones of one kind could keep one of the
    /// other away for ever.
    pub fn pick(&self, typed: bool, size: impl Fn(&Item) -> usize) -> Vec<ItemId> {
        let new = |i: &&Item| i.state(typed).is_new() && !(typed && i.private);
        let (due, read): (Vec<&Item>, Vec<&Item>) =
            self.items.iter().filter(new).partition(|i| i.asks().is_due());
        let keep = read.len().min(PAGE.div_ceil(4));
        let first = due.len().min(PAGE - keep);
        let (due, read) = (&due[..first], &read[..(PAGE - first).min(read.len())]);
        // One that is larger than a page comes alone, and is never skipped.
        let Some(oldest) = self.items.iter().find(new) else {
            return Vec::new();
        };
        let mut left = PAGE_CHARS.saturating_sub(size(oldest));
        let mut out = Vec::new();
        for kind in [due, read] {
            // In their order: what has no room waits, and those behind it too.
            let mut full = false;
            for item in kind {
                if item.id != oldest.id {
                    let takes = if full { usize::MAX } else { size(item) };
                    full |= takes > left;
                    if full {
                        continue;
                    }
                    left -= takes;
                }
                out.push(item.id.clone());
            }
        }
        out
    }

    pub fn beside(&self, typed: bool) -> Beside {
        let mine = || self.items.iter().filter(|i| !(typed && i.private));
        let shown = self.page(typed);
        let waits = |i: &&Item| i.asks().is_due() && i.state(typed) == ItemState::Acknowledged;
        Beside {
            more: mine()
                .filter(|i| i.state(typed).is_new())
                .filter(|i| !shown.is_some_and(|p| p.items.contains(&i.id)))
                .count(),
            still: mine().filter(waits).take(STILL).map(|i| i.id.clone()).collect(),
            due: mine().filter(|i| i.asks().is_due() && !i.state(typed).is_over()).count(),
        }
    }

    /// If there is something that this seat has not seen.
    pub fn has_news(&self, typed: bool) -> bool {
        self.items.iter().any(|i| i.state(typed).is_new() && !(typed && i.private))
    }

    pub(crate) fn deliver(&mut self, id: &PageId, items: &[ItemId], typed: bool) {
        let open = if typed { &mut self.typed } else { &mut self.open };
        match open {
            Some(page) if page.id == *id => page.asked += 1,
            _ => *open = Some(Page { id: id.clone(), items: items.to_vec(), asked: 1 }),
        }
        for item in self.items.iter_mut().filter(|i| items.contains(&i.id)) {
            let state = item.lane(typed);
            if *state == ItemState::Available {
                *state = ItemState::Delivered;
            }
        }
    }

    pub(crate) fn acknowledge(&mut self, id: &PageId, typed: bool) {
        let open = if typed { &mut self.typed } else { &mut self.open };
        if open.as_ref().is_none_or(|p| p.id != *id) {
            return;
        }
        let page = open.take();
        for item in &mut self.items {
            if page.as_ref().is_some_and(|p| p.items.contains(&item.id)) {
                let due = item.need.is_due();
                let state = item.lane(typed);
                if *state == ItemState::Delivered {
                    *state = if due { ItemState::Acknowledged } else { ItemState::Completed };
                }
            }
        }
    }

    /// Something was done that answers all that `is` names.
    pub(crate) fn complete(&mut self, is: impl Fn(&Item) -> bool) {
        for item in self.items.iter_mut().filter(|i| i.need.is_due() && !i.state.is_over()) {
            if is(item) {
                item.state = ItemState::Completed;
                item.typed = ItemState::Completed;
            }
        }
    }

    /// Gives back which of them the seat had seen.
    pub(crate) fn cancel(&mut self, items: &[ItemId], why: CancelWhy) -> Vec<ItemId> {
        let mut seen = Vec::new();
        for item in self.items.iter_mut().filter(|i| items.contains(&i.id)) {
            if !item.state.is_over() {
                let old = item.state.max(item.typed);
                if old != ItemState::Available && !item.private {
                    seen.push(item.id.clone());
                }
                (item.state, item.typed) = (ItemState::Cancelled, ItemState::Cancelled);
                item.why = Some(why);
            }
        }
        seen
    }

    /// Puts in a new one. News about a decision that nobody has fetched yet are
    /// in the newer one; what has to be signed never goes into what is read.
    pub(crate) fn push(&mut self, mut item: Item) {
        let about = item.what.decision().cloned();
        if about.is_some() && item.need == Need::Read {
            for old in &mut self.items {
                let fresh = old.state == ItemState::Available && old.typed == ItemState::Available;
                if fresh && old.need == Need::Read && old.what.decision() == about.as_ref() {
                    item.covers.append(&mut old.covers);
                    item.covers.push(old.id.clone());
                    (old.state, old.typed) = (ItemState::Cancelled, ItemState::Cancelled);
                    old.why = Some(CancelWhy::Superseded);
                }
            }
        }
        self.items.push(item);
        let over = self.items.iter().filter(|i| i.state.is_over()).count();
        if over > KEPT + 50 {
            let mut drop = over - KEPT;
            self.items.retain(|i| {
                let goes = drop > 0 && i.state.is_over();
                drop -= usize::from(goes);
                !goes
            });
        }
    }

    /// Someone new sits there: pages are void and what is due comes again. What
    /// only had to be read is in the brief.
    pub(crate) fn anew(&mut self) {
        self.open = None;
        self.typed = None;
        for item in self.items.iter_mut().filter(|i| !i.state.is_over()) {
            // A private word was for the one before, and stays between the two.
            let state = match (item.private, item.need.is_due()) {
                (true, _) => ItemState::Cancelled,
                (false, true) => ItemState::Available,
                (false, false) => ItemState::Completed,
            };
            (item.state, item.typed) = (state, state);
            item.why = item.private.then_some(CancelWhy::NotNeeded);
        }
    }

    /// The one turn that the seat has to answer now. Others wait behind it, also
    /// those of other topics.
    pub fn turn(&self) -> Option<&TurnId> {
        self.items.iter().filter(|i| i.is_due()).find_map(|i| match &i.what {
            What::Turn(id) => Some(id),
            _ => None,
        })
    }
}
