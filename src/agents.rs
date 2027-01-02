//! What the agents in the panes say of themselves, through their hooks
//! (`nyx agent`) and where they say nothing through what is seen of them, and
//! how an answer from a phone gets to them. Without a window and without a
//! server, so it can be tested: `app::agents` gives it what is heard and seen,
//! and `docs/agents.md` has the whole of it.

pub mod commands;
pub mod convo;
pub mod sight;
pub mod subs;
pub mod talks;
pub mod told;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant, SystemTime};

use nyx_agents::answer::{self, Typed, codex_keys, is_current, is_pending};
use nyx_agents::state::Ask;
use nyx_agents::{Agent, AgentState, Decision, HookEvent, Info, Kind, Shown, Status};

pub use sight::Sight;

use crate::instance::agent::{Process, Told};
use crate::pilot::destination::AgentKind;

/// A hook that did not ask for this long does not wait any more. It asks every
/// 300 ms.
const LISTENS: Duration = Duration::from_millis(2500);
/// One that did not for this long is gone, as it gives up on NyX by then itself:
/// the question was answered at the Mac.
const LEFT: Duration = Duration::from_secs(11);
/// How long an answer is kept for the hook to fetch it.
const FETCHES: Duration = Duration::from_millis(2500);
/// Codex shows its question only when its hook is over. Keys typed before are
/// lost, or are a text in its prompt.
const SHOWS: Duration = Duration::from_millis(700);

const GONE: &str = "this is not asked any more";
pub const NOBODY: &str = "there is no agent in this pane";
pub const KEPT: &str = "this pane is kept on the Mac: a phone neither sees nor uses it";
/// Return would pick one of the answers in the terminal, and most often a yes.
const WAITS: &str = "the agent waits for something that can only be answered in the terminal";
const AT_THE_MAC: &str = "this can only be answered in the terminal: the hook that takes an answer from a phone does not wait";

/// Milliseconds since 1970.
pub fn millis() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

pub fn of_kind(kind: AgentKind) -> Agent {
    match kind {
        AgentKind::Claude => Agent::Claude,
        AgentKind::Codex => Agent::Codex,
    }
}

/// The agents of all panes.
#[derive(Default)]
pub struct Agents {
    panes: HashMap<u64, Known>,
    /// Panes that phones neither see nor use.
    kept: HashSet<u64>,
    /// What a program wrote of itself (OSC 7501) where no agent is known yet.
    said: HashMap<u64, (String, u64)>,
}

/// The agent of one pane.
pub struct Known {
    pub state: AgentState,
    /// `None` when it cannot be told which process it is.
    process: Option<Process>,
    /// The questions a hook waits with, and when it asked last.
    waits: Vec<(String, Instant)>,
    decided: Option<Decided>,
    /// When it asked something last.
    asked: Option<Instant>,
    transcript: Option<(String, PathBuf)>,
    /// The session that its status line showed while nothing of it was written.
    unwritten: Option<String>,
    /// It said something, or something was seen that says how it is.
    heard: bool,
    /// Its program ended.
    over: bool,
    /// When its status line last said which session it shows.
    shown_at: Option<u64>,
}

/// An answer for a hook to fetch.
struct Decided {
    ask: String,
    json: String,
    reply: SyncSender<Result<(), String>>,
    until: Instant,
}

/// How an answer goes to the agent.
#[derive(Debug, PartialEq, Eq)]
pub enum How {
    /// The hook that waits fetches it. Whoever answered hears of it then.
    Fetched,
    /// It is typed, not before this time.
    Typed(Typed, Instant),
}

impl Known {
    fn new(agent: Agent, process: Option<Process>, now: u64) -> Self {
        Self { state: AgentState::new(agent, now), process, waits: Vec::new(), decided: None, asked: None, transcript: None, unwritten: None, heard: false, over: false, shown_at: None }
    }

    /// Which process it is, where that can be told.
    pub fn process(&self) -> Option<Process> {
        self.process
    }

    pub fn shown_at(&self) -> Option<u64> {
        self.shown_at
    }

    /// Its process ended. When that is not known, the pane has to tell.
    fn is_gone(&self) -> bool {
        self.process.is_some_and(|process| !process.runs())
    }

    /// Where its transcript is: as a hook said, or as is usual.
    pub fn transcript(&self) -> Option<PathBuf> {
        let session = self.state.session.as_ref()?;
        let usual = || self.transcript.as_ref().filter(|(id, _)| *id == session.session_id).map(|(_, path)| path.clone());
        session.transcript_path.clone().or_else(usual)
    }

    /// Nothing was said yet: it has a session, waits for the first prompt, and
    /// writes its transcript only from then on, as Codex does.
    pub fn is_new(&self) -> bool {
        let session = self.state.session.as_ref().map(|session| &session.session_id);
        session.is_some() && session == self.unwritten.as_ref() && self.state.status == Status::Idle && self.transcript().is_none()
    }

    /// It did not end.
    pub fn runs(&self) -> bool {
        !self.over && !self.is_gone()
    }

    /// How it is can be told: something says so, and it did not end.
    pub fn is_told(&self) -> bool {
        self.heard && !self.over
    }

    /// Takes back the question before `id` when its hook is gone. An agent that
    /// asks several things at once says of none that it was answered at the Mac,
    /// and the next one would wait behind it for good. Whether there was one.
    fn drop_left(&mut self, id: &str, now: u64, at: Instant) -> bool {
        let first = self.state.ask.as_ref().map(|ask| ask.id.clone()).filter(|first| first != id);
        let left = first.filter(|first| self.waits.iter().any(|(waits, last)| waits == first && at.saturating_duration_since(*last) >= LEFT));
        let Some(first) = left else { return false };
        self.waits.retain(|(waits, _)| *waits != first);
        self.state.withdraw(&first, now).any()
    }

    fn end(&mut self, now: u64) {
        self.over = true;
        self.state.ended(now);
        self.waits.clear();
        self.decided = None;
    }
}

impl Agents {
    pub fn of(&self, pane: u64) -> Option<&Known> {
        self.panes.get(&pane)
    }

    pub fn panes(&self) -> impl Iterator<Item = u64> {
        self.panes.keys().copied()
    }

    pub fn is_kept(&self, pane: u64) -> bool {
        self.kept.contains(&pane)
    }

    /// Keeps `pane` on the Mac, or no longer.
    pub fn keep(&mut self, pane: u64, keep: bool) {
        if keep {
            self.kept.insert(pane);
        } else {
            self.kept.remove(&pane);
        }
    }

    /// The agent in `pane` that `process` is, and whether it is a new one.
    fn speaks(&mut self, pane: u64, agent: Agent, process: Option<Process>, now: u64) -> (&mut Known, bool) {
        // Another process is another agent. One that could not be told is the
        // one that is known.
        let other = |known: &Known| known.over || known.state.agent != agent || process.is_some() && known.process.is_some() && known.process != process;
        if self.panes.get(&pane).is_some_and(other) {
            self.panes.remove(&pane);
        }
        let new = !self.panes.contains_key(&pane);
        let known = self.panes.entry(pane).or_insert_with(|| Known::new(agent, process, now));
        known.process = known.process.or(process);
        known.heard = true;
        (known, new)
    }

    /// Takes in which session the status line of Codex shows in `pane`, where it is
    /// `process`. Whether anything is different now.
    pub fn shown(&mut self, pane: u64, shown: &Shown, process: Option<Process>, now: u64) -> bool {
        if process.is_some_and(|process| !process.runs()) {
            // It was sent just before that ended.
            return false;
        }
        let (known, new) = self.speaks(pane, Agent::Codex, process, now);
        let was_new = known.is_new();
        known.shown_at = Some(now);
        known.unwritten = shown.transcript_path.is_none().then(|| shown.session_id.clone());
        let changed = known.state.shown(shown, now).any();
        known.waits.retain(|(id, _)| is_pending(&known.state, id));
        changed || new || known.is_new() != was_new
    }

    /// Takes in what a hook in `pane` said. `phones` says whether one could
    /// answer. What the hook is told, and whether anything is different now.
    pub fn hear(&mut self, pane: u64, event: &HookEvent, process: Option<Process>, phones: bool, now: u64, at: Instant) -> (Told, bool) {
        let kept = self.kept.contains(&pane);
        let (known, new) = self.speaks(pane, event.agent, process, now);
        let had = known.state.asks().count();
        let changed = known.state.apply(event, now).any();
        known.waits.retain(|(id, _)| is_pending(&known.state, id));
        let mut told = Told::Gone;
        if matches!(event.kind, Kind::PermissionAsked { .. })
            && let Some(ask) = known.state.asks().last().filter(|_| known.state.asks().count() > had)
        {
            known.asked = Some(at);
            if event.agent == Agent::Claude && !ask.needs_terminal && phones && !kept {
                known.waits.push((ask.id.clone(), at));
                told = Told::Pending(ask.id.clone());
            }
        }
        (told, changed || new)
    }

    /// A hook asks what became of question `id`. What it is told, and whether
    /// that changed anything: it got the answer, or it is its turn now.
    pub fn result(&mut self, pane: u64, id: &str, now: u64, at: Instant) -> (Told, bool) {
        let kept = self.kept.contains(&pane);
        let Some(known) = self.panes.get_mut(&pane) else { return (Told::Gone, false) };
        if !is_pending(&known.state, id) || kept {
            known.waits.retain(|(waits, _)| waits != id);
            return (Told::Gone, false);
        }
        if let Some(decided) = known.decided.take_if(|decided| decided.ask == id) {
            known.waits.retain(|(waits, _)| waits != id);
            known.state.withdraw(id, now);
            let _ = decided.reply.try_send(Ok(()));
            return (Told::Decision(decided.json), true);
        }
        match known.waits.iter_mut().find(|(waits, _)| waits == id) {
            Some((_, last)) => *last = at,
            None => known.waits.push((id.into(), at)),
        }
        (Told::Pending(id.into()), known.drop_left(id, now, at))
    }

    /// What a text is that a phone says in `pane`: the answer to the question it
    /// gets, or with `None` one that is typed, with Return after it. An error where
    /// it can be neither.
    pub fn takes(&self, pane: u64) -> Result<Option<&Ask>, &'static str> {
        if self.kept.contains(&pane) {
            return Err(KEPT);
        }
        let Some(known) = self.panes.get(&pane).filter(|known| known.state.status == Status::Waiting) else { return Ok(None) };
        known.state.ask.as_ref().filter(|ask| !ask.needs_terminal).map(Some).ok_or(WAITS)
    }

    /// The person answers question `id` of the agent in `pane`. For
    /// [`How::Fetched`] `reply` is told how it went, else the caller tells it.
    pub fn answer(&mut self, pane: u64, id: &str, decision: &Decision, reply: &SyncSender<Result<(), String>>, at: Instant) -> Result<How, String> {
        if self.kept.contains(&pane) {
            return Err(KEPT.into());
        }
        let known = self.panes.get_mut(&pane).ok_or(NOBODY)?;
        let ask = known.state.ask.as_ref().filter(|_| is_current(&known.state, id)).ok_or(GONE)?;
        if known.state.agent == Agent::Codex {
            let typed = codex_keys(ask, decision).map_err(|why| why.to_string())?;
            return Ok(How::Typed(typed, known.asked.map_or(at, |asked| (asked + SHOWS).max(at))));
        }
        let json = answer::claude_output(ask, decision).map_err(|why| why.to_string())?;
        if !known.waits.iter().any(|(waits, last)| waits == id && at.saturating_duration_since(*last) < LISTENS) {
            return Err(AT_THE_MAC.into());
        }
        if known.decided.is_some() {
            return Err("this was answered just now".into());
        }
        known.decided = Some(Decided { ask: id.into(), json, reply: reply.clone(), until: at + FETCHES });
        Ok(How::Fetched)
    }

    /// The keys that answer question `id` were typed. Whether that changed anything.
    pub fn typed(&mut self, pane: u64, id: &str, now: u64) -> bool {
        self.panes.get_mut(&pane).is_some_and(|known| known.state.withdraw(id, now).any())
    }

    /// Whether the keys for question `id` can be typed now.
    pub fn may_type(&self, pane: u64, id: &str) -> Result<(), String> {
        // They wait a moment, in which it may have been kept.
        if self.is_kept(pane) {
            return Err(KEPT.into());
        }
        let known = self.panes.get(&pane).ok_or(NOBODY)?;
        if answer::may_type(&known.state, id) { Ok(()) } else { Err(GONE.into()) }
    }

    /// Gives up on answers that no hook came for. When to look again.
    pub fn due(&mut self, at: Instant) -> Option<Instant> {
        for known in self.panes.values_mut() {
            if let Some(decided) = known.decided.take_if(|decided| decided.until <= at) {
                let _ = decided.reply.try_send(Err(AT_THE_MAC.into()));
            }
        }
        self.panes.values().filter_map(|known| known.decided.as_ref()).map(|decided| decided.until).min()
    }

    /// The program in `pane` wrote its status to the terminal. Whether anything
    /// is different now.
    pub fn wrote(&mut self, pane: u64, text: String, now: u64) -> bool {
        match self.panes.get_mut(&pane).filter(|known| !known.over) {
            Some(known) => {
                known.heard = true;
                known.state.apply_osc7501(&text, now).any()
            }
            // Any program can write it: it counts once an agent is seen there.
            None => {
                self.said.insert(pane, (text, now));
                false
            }
        }
    }

    /// The status line of the agent in `pane` was told to NyX, for the segment
    /// `key`. What is different now of what it runs with.
    pub fn shows(&mut self, pane: u64, key: &str, text: &str) -> bool {
        let known = self.panes.get_mut(&pane).filter(|known| !known.over && known.state.agent.program() == key);
        known.is_some_and(|known| known.state.says(Info::of_status_line(text)).any())
    }

    /// An agent was seen in front in `pane`, at `now`. Whether anything is
    /// different now.
    pub fn saw(&mut self, pane: u64, sight: Sight, now: u64) -> bool {
        let old = self.panes.get(&pane);
        if old.is_some_and(|known| known.over && known.process == Some(sight.process)) {
            // It was seen just before it ended.
            return false;
        }
        let same = old.filter(|known| !known.over).is_some_and(|known| known.state.agent == sight.agent && known.process.is_none_or(|process| process == sight.process));
        if !same {
            if old.is_some_and(|known| known.process.is_some_and(Process::runs)) {
                // It was told of since this was seen, or that one waits in the background.
                return false;
            }
            self.panes.insert(pane, Known::new(sight.agent, Some(sight.process), now));
        }
        let Some(known) = self.panes.get_mut(&pane) else { return false };
        known.process = Some(sight.process);
        let had = known.transcript();
        known.transcript = sight.transcript.or(known.transcript.take());
        let mut changed = !same;
        if let Some(file) = &sight.file {
            changed |= known.state.apply_session_file(file, now).any();
            known.heard |= known.state.session.is_some();
        }
        if let Some((text, at)) = self.said.remove(&pane) {
            known.heard = true;
            changed |= known.state.apply_osc7501(&text, at).any();
        }
        known.waits.retain(|(id, _)| is_pending(&known.state, id));
        changed || known.transcript() != had
    }

    /// Ends the agents whose process is gone. The panes in which one was.
    pub fn sweep(&mut self, now: u64) -> Vec<u64> {
        let gone = self.panes.iter_mut().filter(|(_, known)| !known.over && known.is_gone());
        gone.map(|(pane, known)| {
            known.end(now);
            *pane
        })
        .collect()
    }

    /// A command starts in `pane`, or ended there. An agent that was suspended
    /// goes on.
    pub fn command(&mut self, pane: u64, starts: bool, now: u64) {
        self.said.remove(&pane);
        let Some(known) = self.panes.get_mut(&pane) else { return };
        if known.process.is_some_and(Process::runs) {
            return;
        }
        if starts {
            self.panes.remove(&pane);
        } else if !known.over {
            known.end(now);
        }
    }

    /// `pane` is closed.
    pub fn close(&mut self, pane: u64) {
        self.panes.remove(&pane);
        self.kept.remove(&pane);
        self.said.remove(&pane);
    }
}

#[cfg(test)]
mod live;
#[cfg(test)]
pub(crate) mod tests;
