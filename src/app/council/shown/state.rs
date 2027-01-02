//! What the person chose in the surface of a window: which form, which view,
//! what is selected, what is half written. None of it is in the Council.

use std::collections::{BTreeMap, BTreeSet};

use nyx_council::{BranchId, Council, DecisionId, EvidenceId, MAX_NOTE, MAX_TURN, MemId, Mode, SeatId, Seq, TurnId, WAKES};

use crate::tabs::Rename;
use crate::ui::council::{Area, CouncilAct, CouncilView, FieldId, Follow, Form, PanelId, Scrolled, To, View};

/// What is ticked before the start. Nothing is, at first, but the seats.
#[derive(Clone, Debug, PartialEq)]
pub struct StartChoice {
    pub mode: Mode,
    /// Of the agents that were offered, by their place.
    pub seats: BTreeSet<usize>,
    pub wake: bool,
    pub commits: bool,
    pub shared: bool,
}

impl Default for StartChoice {
    fn default() -> Self {
        Self { mode: Mode::Build, seats: BTreeSet::from([0, 1]), wake: false, commits: false, shared: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceState {
    pub form: Form,
    /// None: what fits the mode and how far it is.
    pub view: Option<View>,
    pub branch: BranchId,
    /// The list of branches is open.
    pub branches: bool,
    pub selected: Option<DecisionId>,
    /// The person went into the point.
    pub inside: bool,
    pub turn: Option<TurnId>,
    pub piece: Option<EvidenceId>,
    /// A turn whose branch is being named.
    pub fork: Option<TurnId>,
    /// Turns that are shown whole.
    pub unfolded: BTreeSet<TurnId>,
    /// The agreed rows are shown one by one.
    pub rows: bool,
    /// Only where minds changed.
    pub turning: bool,
    /// How many turns are laid out.
    pub turns: usize,
    pub to: To,
    /// Who has the keys inside the surface.
    pub writes: Option<FieldId>,
    /// What is half written: for each field, and by point.
    pub drafts: BTreeMap<(FieldId, Option<DecisionId>), Rename>,
    pub panel: Option<PanelId>,
    /// Looking back: the moment.
    pub replay: Option<Seq>,
    /// A moment that is kept, to compare another with it.
    pub marked: Option<Seq>,
    /// The last event when that began.
    pub looked_from: Option<Seq>,
    /// The last event the person has seen in the talk.
    pub seen: Seq,
    /// The branch that is compared with the one in view.
    pub other: Option<BranchId>,
    pub record: Option<MemId>,
    pub start: StartChoice,
    pub scrolled: Scrolled,
}

impl Default for SurfaceState {
    fn default() -> Self {
        let mut scrolled = Scrolled::default();
        // A talk begins at its end.
        scrolled[Area::Talk as usize] = f32::INFINITY;
        Self {
            form: Form::Rest,
            view: None,
            branch: BranchId::main(),
            branches: false,
            selected: None,
            inside: false,
            turn: None,
            piece: None,
            fork: None,
            unfolded: BTreeSet::new(),
            rows: false,
            turning: false,
            turns: TURNS,
            to: To::All,
            writes: None,
            drafts: BTreeMap::new(),
            panel: None,
            replay: None,
            marked: None,
            looked_from: None,
            seen: 0,
            other: None,
            record: None,
            start: StartChoice::default(),
            scrolled,
        }
    }
}

/// Letters an objective can have.
const OBJECTIVE: usize = 2_000;

/// Turns that are laid out at once.
pub const TURNS: usize = 40;

impl SurfaceState {
    /// Which point a field is about: a draft belongs to its topic.
    fn about(&self, id: FieldId) -> (FieldId, Option<DecisionId>) {
        let topic = matches!(id, FieldId::Say | FieldId::Own) && self.view != Some(View::Talk);
        (id, self.selected.clone().filter(|_| topic && (self.inside || id == FieldId::Own)))
    }

    /// The point that what is written in the field goes to. None: open talk.
    pub fn topic(&self) -> Option<&DecisionId> {
        self.selected.as_ref().filter(|_| self.inside && self.view != Some(View::Talk))
    }

    pub fn draft(&self, id: FieldId) -> Option<&Rename> {
        self.drafts.get(&self.about(id))
    }

    /// The text of a field, to change it.
    pub fn edit(&mut self, id: FieldId) -> &mut Rename {
        let most = match id {
            FieldId::Say if matches!(self.to, To::One(_)) => MAX_NOTE,
            FieldId::Say => MAX_TURN,
            FieldId::Own => nyx_council::MAX_WORDING,
            FieldId::Objective => OBJECTIVE,
            FieldId::Limit => 3,
            FieldId::Fork => 40,
            FieldId::Find => 200,
            FieldId::Why => nyx_council::MAX_SHORT,
        };
        let start = if id == FieldId::Limit { WAKES.to_string() } else { String::new() };
        self.drafts.entry(self.about(id)).or_insert_with(|| Rename::new(&start, true).holding(most))
    }

    /// What was written is sent: the field is empty again.
    pub fn sent(&mut self, id: FieldId) {
        self.drafts.remove(&self.about(id));
        if id != FieldId::Say {
            self.writes = None;
        }
        // The next word goes to all again: a whisper is for once.
        if id == FieldId::Say {
            self.to = To::All;
        }
    }

    /// How often NyX may wake, as it is written in the start.
    pub fn limit(&self) -> Option<u32> {
        self.draft(FieldId::Limit).map_or(Some(WAKES), |d| d.text.trim().parse().ok()).filter(|n| (1..=999).contains(n))
    }

    /// Scrolls a part by these points, which can go as far as `most`.
    pub fn scroll(&mut self, (area, most): (Area, f32), by: f32) {
        let at = &mut self.scrolled[area as usize];
        let to = (at.min(most) + by).clamp(0.0, most);
        // At its end a talk stays there when more comes.
        *at = if area == Area::Talk && to >= most { f32::INFINITY } else { to };
    }

    /// Carries out an act that only changes what is in view. False: it is for
    /// the Council or the app.
    pub fn take(&mut self, act: &CouncilAct, v: &CouncilView, council: Option<&Council>) -> bool {
        match act {
            CouncilAct::Cycle => self.form = self.form.next(),
            CouncilAct::Peek => self.form = Form::Compact,
            CouncilAct::Open => self.form = Form::Open,
            CouncilAct::OpenAt(id) => {
                self.form = Form::Open;
                self.go(id.clone());
            }
            CouncilAct::Back => self.back(v),
            CouncilAct::Bigger => self.form = if self.form == Form::Focused { Form::Open } else { Form::Focused },
            CouncilAct::Close => (self.form, self.writes) = (Form::Rest, None),
            CouncilAct::Show(view) => {
                (self.view, self.panel, self.inside) = (Some(*view), None, false);
                if *view == View::Talk {
                    self.scrolled[Area::Talk as usize] = f32::INFINITY;
                    self.seen = council.map_or(self.seen, |c| c.seq);
                }
                self.at_least_open();
            }
            CouncilAct::Panel(id) => {
                (self.panel, self.writes) = (Some(*id), None);
                self.scrolled[Area::Panel as usize] = 0.0;
                self.at_least_open();
                // It is changed from what it is, and not written anew.
                if let Some(o) = council.filter(|_| *id == PanelId::Objective).and_then(|c| c.state(&self.branch)).and_then(|s| s.objective()) {
                    self.drafts.insert((FieldId::Objective, None), Rename::new(&o.text, true).holding(OBJECTIVE));
                    self.writes = Some(FieldId::Objective);
                }
            }
            CouncilAct::CompareWith(id) => {
                (self.other, self.branches) = (Some(id.clone()), false);
                return self.take(&CouncilAct::Panel(PanelId::Compare), v, council);
            }
            CouncilAct::Compare => {
                let can = if self.replay.is_some() { self.marked.is_some() } else { council.is_some_and(|c| c.branches.len() > 1) };
                return !can || self.take(&CouncilAct::Panel(PanelId::Compare), v, council);
            }
            CouncilAct::MarkMoment => self.marked = if self.marked == self.replay { None } else { self.replay },
            CouncilAct::ClosePanel => (self.panel, self.writes) = (None, None),
            CouncilAct::Branches => self.branches = !self.branches,
            CouncilAct::Branch(id) => {
                (self.branch, self.branches, self.inside, self.turn) = (id.clone(), false, false, None);
                self.selected = None;
            }
            CouncilAct::Move(by) => self.step(*by, v, |_| true),
            CouncilAct::MoveOpen(by) => self.step(*by, v, |r| r.shape.weight() >= 6 || r.needs_you),
            CouncilAct::Select(id) => {
                // A second click goes in.
                self.inside = self.selected.as_ref() == Some(id);
                self.selected = Some(id.clone());
                self.scrolled[Area::Point as usize] = 0.0;
                self.at_least_open();
            }
            CouncilAct::Unfold => self.rows = true,
            CouncilAct::SelectTurn(id) => {
                if self.turn.as_ref() == Some(id) {
                    self.fold(id.clone());
                }
                self.turn = Some(id.clone());
            }
            CouncilAct::Follow(to) => self.follow(to),
            CouncilAct::Enter => self.enter(v),
            CouncilAct::Fold => match self.turn.clone() {
                Some(id) => self.fold(id),
                None => self.rows = !self.rows,
            },
            CouncilAct::TurningPoints => self.turning = !self.turning,
            CouncilAct::Older if self.turning => self.turning = false,
            CouncilAct::Older => self.turns += TURNS,
            CouncilAct::Write(id, at) => self.write(*id, *at),
            CouncilAct::NextReceiver => {
                let all: Vec<To> = v.field.iter().flat_map(|f| f.receivers.iter().map(|r| r.2)).collect();
                let n = all.iter().position(|to| *to == self.to).map_or(0, |n| n + 1);
                self.to = all.get(n).or(all.first()).copied().unwrap_or_default();
            }
            CouncilAct::Receiver(to) => {
                self.to = *to;
                self.at_least_open();
                if self.view != Some(View::Talk) && self.topic().is_none() {
                    self.view = Some(View::Talk);
                }
                self.write(FieldId::Say, None);
            }
            CouncilAct::AskFork(id) => {
                self.fork = Some(id.clone());
                self.write(FieldId::Fork, None);
            }
            CouncilAct::AskOwn(id) => {
                self.go(id.clone());
                self.write(FieldId::Own, None);
            }
            CouncilAct::Past => {
                let last = council.and_then(|c| moments(c, &self.branch).last().map(|m| m.0));
                self.replay = last;
                self.looked_from = council.map(|c| c.seq);
                (self.writes, self.panel) = (None, None);
                self.at_least_open();
            }
            CouncilAct::Moment(seq) => self.replay = Some(*seq),
            CouncilAct::Step(by) => {
                if let (Some(c), Some(at)) = (council, self.replay) {
                    let all = moments(c, &self.branch);
                    let to = if *by < 0 { all.iter().rev().find(|m| m.0 < at) } else { all.iter().find(|m| m.0 > at) };
                    self.replay = to.map(|m| m.0).or(Some(at));
                }
            }
            CouncilAct::StepOne(by) => {
                let last = council.map_or(1, |c| c.seq.max(1));
                self.replay = self.replay.map(|at| at.saturating_add_signed(i64::from(*by)).clamp(1, last));
            }
            CouncilAct::Now => self.leave_the_past(),
            CouncilAct::Memory(id) => self.record = if self.record.as_ref() == Some(id) { None } else { Some(id.clone()) },
            CouncilAct::Mode(mode) if v.panel.as_ref().is_some_and(|p| p.id() == PanelId::Start) => self.start.mode = *mode,
            CouncilAct::Seat(n) => {
                if !self.start.seats.remove(n) {
                    self.start.seats.insert(*n);
                }
            }
            CouncilAct::Wake => self.start.wake = !self.start.wake,
            CouncilAct::Commits => self.start.commits = !self.start.commits,
            CouncilAct::Shared => self.start.shared = !self.start.shared,
            _ => return false,
        }
        true
    }

    fn at_least_open(&mut self) {
        if matches!(self.form, Form::Rest | Form::Compact) {
            self.form = Form::Open;
        }
    }

    fn leave_the_past(&mut self) {
        (self.replay, self.looked_from, self.marked) = (None, None, None);
        if self.panel == Some(PanelId::Compare) {
            self.panel = None;
        }
    }

    fn write(&mut self, id: FieldId, at: Option<usize>) {
        self.at_least_open();
        if id == FieldId::Say && self.view != Some(View::Talk) && self.topic().is_none() {
            // There is a field under the talk and under a point.
            self.view = Some(View::Talk);
        }
        self.writes = Some(id);
        let edit = self.edit(id);
        match at {
            Some(at) if edit.preedit.is_empty() => {
                let at = at.min(edit.text.len());
                (edit.cursor, edit.all) = ((0..=at).rev().find(|i| edit.text.is_char_boundary(*i)).unwrap_or(0), false);
            }
            Some(_) => {}
            None => edit.end(),
        }
    }

    /// To a point, where it is shown.
    fn go(&mut self, id: DecisionId) {
        (self.view, self.selected, self.inside, self.panel) = (Some(View::Plan), Some(id), true, None);
        self.scrolled[Area::Point as usize] = 0.0;
    }

    fn follow(&mut self, to: &Follow) {
        self.at_least_open();
        match to {
            Follow::Point(id) => self.go(id.clone()),
            Follow::Turn(id) => {
                (self.view, self.turn, self.panel, self.inside) = (Some(View::Talk), Some(id.clone()), None, false);
                // It may be one of the older ones.
                (self.turning, self.turns) = (false, usize::MAX);
            }
            Follow::Evidence(id) => {
                let again = self.view == Some(View::Evidence) && self.piece.as_ref() == Some(id);
                (self.view, self.panel) = (Some(View::Evidence), None);
                self.piece = (!again).then(|| id.clone());
            }
        }
    }

    fn fold(&mut self, id: TurnId) {
        if !self.unfolded.remove(&id) {
            self.unfolded.insert(id);
        }
    }

    /// One step out: of the field, a panel, the past, a point, a form.
    fn back(&mut self, v: &CouncilView) {
        if let Some(id) = self.writes.take() {
            // The draft stays, but for what has no meaning without its field.
            if id == FieldId::Fork {
                self.fork = None;
            }
        } else if self.branches {
            self.branches = false;
        } else if self.panel.is_some() {
            self.panel = None;
        } else if self.replay.is_some() {
            self.leave_the_past();
        } else if self.inside && v.form != Form::Compact {
            self.inside = false;
        } else if self.turn.is_some() && self.form != Form::Compact {
            self.turn = None;
        } else {
            self.form = self.form.back();
        }
    }

    fn enter(&mut self, v: &CouncilView) {
        match v.head.view {
            _ if self.form == Form::Compact => {
                self.form = Form::Open;
                self.inside = self.selected.is_some();
            }
            View::Plan if self.selected.is_some() => self.inside = true,
            View::Plan => self.step(1, v, |_| true),
            View::Talk => {
                if let Some(id) = self.turn.clone() {
                    self.fold(id);
                }
            }
            View::Evidence => {}
        }
    }

    /// To the next of what is in view: a row, a turn or a piece.
    fn step(&mut self, by: i32, v: &CouncilView, wanted: impl Fn(&crate::ui::council::RowView) -> bool) {
        fn next<T: PartialEq + Clone>(all: &[T], here: Option<&T>, by: i32) -> Option<T> {
            let n = here.and_then(|h| all.iter().position(|t| t == h));
            let to = match n {
                Some(n) => n.saturating_add_signed(by as isize).min(all.len().saturating_sub(1)),
                None if by < 0 => all.len().checked_sub(1)?,
                None => 0,
            };
            all.get(to).cloned()
        }
        match v.head.view {
            View::Talk => {
                let all: Vec<TurnId> = v.talk.turns.iter().map(|t| t.id.clone()).collect();
                self.turn = next(&all, self.turn.as_ref(), by);
            }
            View::Evidence => {
                let all: Vec<EvidenceId> = v.evidence.pieces.iter().map(|e| e.id.clone()).collect();
                self.piece = next(&all, self.piece.as_ref(), by);
            }
            View::Plan => {
                // Those that are wanted, and where it stands now.
                let here = self.selected.clone();
                let rows = v.rows.iter().filter(|r| r.folded == 0 && (wanted(r) || Some(&r.id) == here.as_ref()));
                let all: Vec<DecisionId> = rows.map(|r| r.id.clone()).collect();
                let to = next(&all, here.as_ref(), by);
                if to.is_some() {
                    self.selected = to;
                    self.scrolled[Area::Point as usize] = 0.0;
                }
            }
        }
    }
}

/// The moments of a branch that mattered, with the seat whose mind changed.
/// Before a branch began they are those of where it came from.
pub fn moments(council: &Council, branch: &BranchId) -> Vec<(Seq, Option<SeatId>)> {
    let mut way = vec![(branch.clone(), Seq::MAX)];
    while let Some(b) = way.last().and_then(|(id, _)| council.branch(id)).filter(|b| !b.id.is_main()) {
        let until = b.at.min(way.last().map_or(Seq::MAX, |w| w.1));
        way.push((b.parent.clone(), until));
    }
    let here = |e: &nyx_council::Event| way.iter().any(|(id, until)| *id == e.branch && e.seq <= *until);
    let mut out: BTreeMap<Seq, Option<SeatId>> = council.log().events().filter(|e| e.matters() && here(e)).map(|e| (e.seq, None)).collect();
    if let Some(state) = council.state(branch) {
        for d in &state.decisions {
            out.extend(nyx_council::turning_points(state, &d.id).into_iter().map(|t| (t.at, Some(t.seat))));
        }
    }
    out.into_iter().collect()
}
