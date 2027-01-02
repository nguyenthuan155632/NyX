//! What a window shows of a Council: [`shown`] makes a [`CouncilView`] of the
//! Council as the person may see it, of what the person chose in the window
//! ([`SurfaceState`]), and of what only the app knows ([`Around`]). It reads and
//! gives back data, so all of it is tested without a window.

#[path = "shown/needs.rs"]
mod needs;
#[path = "shown/panels.rs"]
mod panels;
#[path = "shown/rows.rs"]
mod rows;
#[path = "shown/spoken.rs"]
mod spoken;
#[path = "shown/state.rs"]
mod state;
#[path = "shown/talk.rs"]
mod talk;
#[cfg(test)]
#[path = "shown/tests.rs"]
mod tests;
#[path = "shown/told.rs"]
mod told;
#[path = "shown/topic.rs"]
mod topic;

use nyx_council::memory::{Grants, Memory};
use nyx_council::{AgentKind, Asked, BranchState, Council, Head, Millis, Mode, Need, Past, Phase, SeatId, SeatState, Seq, State};

pub use spoken::{Role, Spoken};
pub use state::{StartChoice, SurfaceState};

use crate::ui::council::{BranchBar, BranchRow, Button, CouncilAct, CouncilView, FieldId, HeadView, Lane, LaneView, NoticeView, PanelId, ReplayView, colors::Ink};

fn button(text: impl Into<String>, act: CouncilAct) -> Button {
    Button::new(text, act)
}

/// What the app knows beside the Council.
#[derive(Clone, Debug, Default)]
pub struct Around<'a> {
    pub light: bool,
    /// Seconds from UTC to the time here.
    pub offset: i64,
    /// What each does, from its hooks: "reads remote.rs".
    pub live: &'a [(SeatId, String)],
    /// They work in one folder.
    pub same_folder: bool,
    /// They have news, and NyX may not wake them.
    pub news: &'a [SeatId],
    /// Nothing can be written.
    pub cannot_save: bool,
    /// One line that answers what the person did, or tells of something that
    /// failed.
    pub says: Option<&'a str>,
    /// NyX was ended in the middle of it. What is not sure about the record.
    pub stopped: Option<Option<&'a str>>,
    /// A moment that is looked at, made by [`Council::at`] or [`Past::near`].
    pub past: Option<&'a Past>,
    /// The moment that was marked ([`SurfaceState::marked`]), to compare it.
    pub marked: Option<&'a Past>,
    /// The first event that cannot be read.
    pub damaged: Option<Seq>,
    pub memory: Option<&'a Memory>,
    /// The first line of the memory that cannot be read.
    pub memory_damaged: Option<usize>,
    pub grants: Option<&'a Grants>,
    /// Who can be asked to take part, for the start.
    pub agents: &'a [Agent],
    /// Where they would work: "Each in a folder of its own, from main."
    pub folder: &'a str,
    /// Since the start was pressed: how far each is.
    pub starting: bool,
    /// Why it cannot start.
    pub wrong: Option<&'a str>,
}

/// An agent that can take part.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub kind: AgentKind,
    /// The name of its tab where there are two of a program.
    pub name: String,
    pub about: String,
    pub taken: bool,
    pub accepts_all: bool,
}

/// What everything is read from: the Council now, or as it was.
struct Source<'a> {
    head: &'a Head,
    state: &'a State,
    st: &'a SurfaceState,
    around: &'a Around<'a>,
    past: bool,
    /// What only the person can do now, the most pressing first.
    needs: Vec<Need>,
}

impl Source<'_> {
    /// As `Visible::name` has it for the person, which there is none of for the
    /// past: letters as long as a blind round is not judged.
    fn name(&self, seat: SeatId) -> String {
        if let Some(blind) = self.state.blind.as_ref().filter(|b| !b.is_open()) {
            return blind.letters.get(&seat).cloned().unwrap_or_default();
        }
        let name = self.state.seat(seat).map_or("", |s| s.agent.name());
        let twice = self.state.seats.iter().filter(|s| s.agent.name() == name).count() > 1;
        if twice { format!("{name} ({seat})") } else { name.to_owned() }
    }

    /// A text without the signs of its author while names are hidden.
    fn text(&self, text: &str) -> String {
        if !self.is_blind() {
            return text.to_owned();
        }
        let models = self.state.seats.iter().flat_map(|s| &s.occupants);
        let models: Vec<&str> = models.filter_map(|o| o.model.as_deref()).collect();
        nyx_council::scrub(text, &models)
    }

    fn is_blind(&self) -> bool {
        self.state.blind.as_ref().is_some_and(|b| !b.is_open())
    }

    fn lane(&self, seat: SeatId) -> usize {
        self.state.seats.iter().position(|s| s.id == seat).unwrap_or(0)
    }

    fn title(&self, id: &nyx_council::DecisionId) -> String {
        self.state.decision(id).map_or_else(|| id.to_string(), |d| self.text(&d.title))
    }

    /// "10:14", here.
    fn clock(&self, at: Millis) -> String {
        let minutes = (at as i64 / 1000 + self.around.offset).div_euclid(60);
        format!("{:02}:{:02}", minutes.div_euclid(60).rem_euclid(24), minutes.rem_euclid(60))
    }
}

/// The view of `council`, which goes on from the view `before`: with the same
/// contents it has the same revision, and nothing is laid out again. Without a
/// Council it is the start of one.
pub fn shown(council: Option<&Council>, st: &SurfaceState, around: &Around, before: Option<&CouncilView>) -> CouncilView {
    let none = Council::new();
    let now = council.unwrap_or(&none);
    let past = around.past.filter(|_| st.replay.is_some());
    let (head, state) = match past {
        Some(p) => (p.head(), p.state()),
        None => (&**now, now.state(&st.branch).unwrap_or_else(|| now.main())),
    };
    let needs = if past.is_some() { Vec::new() } else { now.needs(&st.branch) };
    let src = Source { head, state, st, around, past: past.is_some(), needs };
    let mut view = CouncilView {
        form: st.form,
        light: around.light,
        kept: before.map(|b| b.kept.clone()).unwrap_or_default(),
        scrolled: st.scrolled,
        head: heading(&src, now),
        lanes: lanes(&src),
        rows: rows::rows(&src),
        proposals: rows::proposals(&src),
        talk: talk::talk(&src),
        evidence: talk::evidence(&src),
        topic: st.selected.as_ref().and_then(|id| topic::topic(&src, id)),
        inside: st.inside && st.selected.as_ref().is_some_and(|id| state.decision(id).is_some()),
        replay: st.replay.map(|at| replay(&src, now, at)),
        ..CouncilView::default()
    };
    view.head.evidence = view.evidence.pieces.len();
    if past.is_none() && council.is_some() {
        needs::add(&src, now, &mut view);
        view.field = Some(talk::field(&src));
    }
    notices(&src, &mut view);
    if council.is_none() {
        // There is no word for how it is shared, and no view to go to.
        (view.head.word, view.head.line) = (String::new(), String::new());
    }
    view.panel = st.panel.or((council.is_none()).then_some(PanelId::Start)).and_then(|id| panels::panel(&src, now, id, &mut view));
    view.writes = st.writes.map(|id| (id, enter(st, &view, id)));
    if view.main.is_none() {
        view.main = topic_main(&view);
    }
    view.revision = match before {
        Some(b) if b.same(&view) => b.revision,
        Some(b) => b.revision + 1,
        None => 1,
    };
    view
}

/// What ↩ does in a field.
fn enter(st: &SurfaceState, v: &CouncilView, id: FieldId) -> Option<CouncilAct> {
    match id {
        FieldId::Say => Some(CouncilAct::Send),
        FieldId::Own => st.selected.clone().map(CouncilAct::DecideOwn),
        FieldId::Fork => st.turn.clone().map(CouncilAct::Fork),
        FieldId::Why => Some(CouncilAct::Reject),
        // These are ended by what the panel does, with ⌘↩.
        FieldId::Objective | FieldId::Limit | FieldId::Find => v.panel.is_none().then_some(CouncilAct::Back),
    }
}

/// With nothing else to approve, ⌘↩ is for what the topic asks to confirm.
fn topic_main(v: &CouncilView) -> Option<CouncilAct> {
    let t = v.topic.as_ref().filter(|_| v.panel.is_none() && v.writes.is_none())?;
    t.buttons.iter().find(|b| b.keys == "⌘↩" && !b.off).map(|b| b.act.clone())
}

fn heading(src: &Source, now: &Council) -> HeadView {
    let (head, state) = (src.head, src.state);
    let sealed = state.is_sealed();
    let one = state.envelopes.iter().any(|e| e.is_closed() && e.asks != Asked::Proposal);
    let (word, ink) = match () {
        () if src.past => ("Past".to_owned(), Ink::Link),
        () if head.closed => ("Closed".into(), Ink::Dim),
        () if head.paused => ("Paused".into(), Ink::Need),
        () if sealed => ("Sealed".into(), Ink::Text),
        () if state.phase == Phase::Forming => ("Forming".into(), Ink::Dim),
        () => ("Open".into(), Ink::Text),
    };
    let mut line = match () {
        () if head.closed => "Closed. It can be read, and nothing is added.".to_owned(),
        () if head.paused => "Paused. Nobody is woken and nothing is taken until you go on.".into(),
        () if sealed => format!("Sealed. {} {}", nobody(state.seats.len()), ready(src)),
        () if state.phase == Phase::Forming => "They are asked to join. Nothing is shared yet.".into(),
        () if one => "Open, with one question sealed. Nobody sees another's answer before all are in.".into(),
        () => "Open. What they publish here both can read.".into(),
    };
    if state.seats.len() > 2 {
        line = line.replace("both can read", "all can read");
    }
    if sealed && src.around.same_folder {
        line.push_str(" They work in the same folder, so this rests on them.");
    }
    if src.past {
        line = format!("As it was. {line}");
    }
    HeadView {
        word,
        ink,
        line,
        sealed,
        dotted: src.around.same_folder,
        paused: head.paused,
        past: src.past,
        blind: src.is_blind(),
        view: src.st.view.unwrap_or_else(|| first_view(state)),
        objective: state.objective().map(|o| src.text(&o.text)).unwrap_or_default(),
        branch: branches(src, now),
        ..HeadView::default()
    }
}

/// Talk while ideas are looked for and until there is a plan, else the plan.
fn first_view(state: &State) -> crate::ui::council::View {
    use crate::ui::council::View;
    match state.mode {
        Mode::Explore => View::Talk,
        Mode::Debate if state.decisions.is_empty() && !state.is_sealed() && !state.turns.is_empty() => View::Talk,
        _ => View::Plan,
    }
}

fn nobody(n: usize) -> &'static str {
    if n > 2 { "None of them sees the others' work." } else { "Neither sees the other's work." }
}

/// "Claude Code is ready, Codex writes."
fn ready(src: &Source) -> String {
    let Some(e) = src.state.waiting(Asked::Proposal) else { return String::new() };
    let each: Vec<String> = e.from.iter().map(|s| format!("{} {}", src.name(*s), if e.sealed.contains_key(s) { "is ready" } else { "writes" })).collect();
    format!("{}.", each.join(", "))
}

fn branches(src: &Source, now: &Council) -> Option<BranchBar> {
    if now.branches.len() < 2 {
        return None;
    }
    let here = src.st.branch.clone();
    let name = |b: &nyx_council::Branch| if b.id.is_main() { "main talk".to_owned() } else { b.name.clone() };
    let all = now.branches.iter().map(|b| {
        let parent = now.branch(&b.parent).filter(|_| !b.id.is_main()).map(|p| format!("from {}", name(p)));
        let state = match &b.state {
            BranchState::Open => None,
            BranchState::Resting => Some("rests".to_owned()),
            BranchState::Archived(why) if why.is_empty() => Some("set aside".into()),
            BranchState::Archived(why) => Some(format!("set aside: {why}")),
            BranchState::Merged => Some("taken over".into()),
        };
        let from = parent.into_iter().chain(state).collect::<Vec<_>>().join(", ");
        BranchRow { id: b.id.clone(), name: name(b), from, here: b.id == here }
    });
    let all: Vec<BranchRow> = all.collect();
    let name = all.iter().find(|b| b.here).map_or_else(|| "main talk".into(), |b| b.name.clone());
    Some(BranchBar { name, main: here.is_main(), open: src.st.branches, all })
}

fn lanes(src: &Source) -> Vec<LaneView> {
    let (mut programs, mut other) = (0u8, 2u8);
    let waiting = src.state.waiting(Asked::Proposal);
    let each = src.state.seats.iter().map(|s| {
        // The first of each program has its colour; any more have their own.
        let first = programs & (1 << s.agent as u8) == 0;
        programs |= 1 << s.agent as u8;
        let ink = if first { s.agent as u8 } else { other };
        other += u8::from(!first);
        let (state, sealed) = (s.state, waiting.and_then(|e| e.sealed.get(&s.id)));
        let words = match state {
            SeatState::Invited => "asked to join",
            SeatState::Gone => "has ended",
            SeatState::Left => "left",
            SeatState::Present if src.head.closed => "was here",
            SeatState::Present if sealed.is_some() => "is ready",
            SeatState::Present if waiting.is_some_and(|e| e.from.contains(&s.id)) => "writes",
            SeatState::Present => "is here",
        };
        let live = src.around.live.iter().find(|(seat, _)| *seat == s.id && !src.past && state == SeatState::Present);
        LaneView {
            name: src.name(s.id),
            lane: Lane { ink, gone: matches!(state, SeatState::Gone | SeatState::Left) },
            state: words.to_owned(),
            // What a program says of its work could tell who it is.
            now: live.filter(|_| !src.is_blind()).map(|(_, words)| words.clone()),
            unsure: state == SeatState::Present && !s.sure.is_sure(),
            guided: sealed.is_some_and(|s| s.knew.advice),
        }
    });
    each.collect()
}

/// What is said over all else.
fn notices(src: &Source, v: &mut CouncilView) {
    let mut say = |ink: Ink, text: String| v.notices.push(NoticeView { ink, text, ..NoticeView::default() });
    if src.around.cannot_save {
        say(Ink::Bad, "Council cannot save. Nothing new is accepted until it can.".into());
    }
    if let Some(why) = src.head.broken.as_ref().filter(|_| !src.past) {
        say(Ink::Bad, format!("The record of this Council is damaged: {why}. It can be read, and nothing is added."));
    }
    if let Some(text) = src.around.says {
        say(Ink::Text, text.to_owned());
    }
    if let Some(n) = v.notices.first_mut().filter(|_| src.around.cannot_save) {
        n.buttons.push(button("Try again", CouncilAct::SaveAgain));
    }
    if let Some(n) = v.notices.last_mut().filter(|_| src.around.says.is_some()) {
        n.buttons.push(button("Close", CouncilAct::Read));
    }
    if !src.past && !src.around.news.is_empty() {
        v.notices.push(needs::news(src));
    }
}

fn replay(src: &Source, now: &Council, at: Seq) -> ReplayView {
    let last = now.seq.max(1);
    let marks: Vec<(Seq, Option<usize>)> = state::moments(now, &src.st.branch).into_iter().map(|(seq, seat)| (seq, seat.map(|s| src.lane(s)))).collect();
    let words = match now.log().get(at) {
        Some(e) => format!("{}  {}", src.clock(e.at), told::told(src, e)),
        None => "The beginning".to_owned(),
    };
    let fork = button("Branch from here, with new sessions", CouncilAct::ForkPast(at)).keys("B").off(now.closed);
    let words = match src.st.marked {
        Some(m) if m == at => format!("{words} · marked"),
        _ => words,
    };
    ReplayView {
        last,
        at,
        marks,
        damaged: src.around.damaged,
        words,
        new: src.st.looked_from.map_or(0, |from| now.log().events().rev().take_while(|e| e.seq > from).filter(|e| e.matters()).count()),
        buttons: vec![fork, button("Back to now", CouncilAct::Now).keys("Esc")],
    }
}
