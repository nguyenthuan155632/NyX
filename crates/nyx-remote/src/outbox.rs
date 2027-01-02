//! What waits to be sent on one connection, and the loop that sends it.
//!
//! Whoever puts something in never waits for the network. Messages are sent in
//! order, and there are only so many of them: a peer that does not take its
//! replies loses the connection. Of the workspace only the newest waits, and of
//! each pane only its newest screen and conversation, so a slow phone skips what
//! it had no time for.

use std::collections::VecDeque;
use std::io;
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::agent_news::{Moment, news};
use crate::latest::{Due as Later, Latest};
use crate::limits::{MAX_AGENT_SUBS, MAX_AGENTS, MAX_TERMS, MAX_WAITING, MAX_WAITING_BYTES, MAX_WATCHED};
use crate::note::{Board, PhoneNote, Reading};
use crate::seal::Sealer;
use crate::sync::{lock, wait};
use crate::term::{TermScreen, TermStatus};
use crate::topic::{Shot, Topic};
use crate::views::{Due, Views};
use crate::whose::Whose;
use crate::wire::{self, FromMac, feature};

#[derive(Default)]
pub(crate) struct Outbox {
    state: Mutex<State>,
    ready: Condvar,
    /// Whether the phone at the other end knows the [notes](crate::AgentItem::is_note) of a
    /// conversation.
    notes_known: bool,
    /// Whether it knows what a Council is.
    council_known: bool,
}

#[derive(Default)]
struct State {
    messages: VecDeque<Vec<u8>>,
    /// How many bytes those have.
    bytes: usize,
    /// The newest workspace, until it is sent.
    newest: Option<Arc<[u8]>>,
    /// The one that was sent last.
    shown: Option<Arc<[u8]>>,
    /// The panes that are open.
    views: Views,
    /// The conversations that are open.
    agents: Latest<Whose, Moment>,
    /// What else is watched.
    topics: Latest<Topic, Shot>,
    /// The notes, when they are watched.
    notes: Option<Reading>,
    /// Whose turn it is of those four, so that none keeps another waiting.
    turn: usize,
    /// Nothing more is taken.
    closed: bool,
}

/// What to send next.
enum Next {
    Message(Vec<u8>),
    Workspace(Arc<[u8]>),
    Term(Due),
    Agent(Later<Whose, Moment>),
    Topic(Arc<Shot>),
    Note(PhoneNote),
    /// Nothing came for as long as was asked.
    Idle,
    End,
}

impl State {
    /// Whether `message` can wait too. A single one always can.
    fn has_room(&self, message: &[u8]) -> bool {
        self.messages.is_empty() || self.messages.len() < MAX_WAITING && self.bytes + message.len() <= MAX_WAITING_BYTES
    }

    /// The next of what is watched, of each kind in turn.
    fn watched(&mut self) -> Option<Next> {
        const KINDS: usize = 4;
        (0..KINDS).find_map(|_| {
            self.turn = (self.turn + 1) % KINDS;
            match self.turn {
                0 => self.views.next().map(Next::Term),
                1 => self.agents.next().map(Next::Agent),
                2 => self.notes.as_mut().and_then(Reading::next).map(Next::Note),
                _ => self.topics.next().map(|due| Next::Topic(due.to)),
            }
        })
    }
}

impl Outbox {
    /// For a phone that said it knows these [features](crate::feature).
    pub(crate) fn knowing(knows: &[String]) -> Self {
        let has = |name| knows.iter().any(|feature| feature == name);
        Self { notes_known: has(feature::AGENT_NOTES), council_known: has(feature::COUNCIL), ..Self::default() }
    }

    pub(crate) fn knows_notes(&self) -> bool {
        self.notes_known
    }

    pub(crate) fn knows_council(&self) -> bool {
        self.council_known
    }

    /// Send `message` after what waits already. `false` when it is not taken:
    /// too much waits, or the connection ends.
    pub(crate) fn send(&self, message: Vec<u8>) -> bool {
        self.reply_and(message, |_| {})
    }

    /// Send `message`, and with it do what makes something follow it.
    fn reply_and(&self, message: Vec<u8>, with: impl FnOnce(&mut State)) -> bool {
        let mut state = lock(&self.state);
        if state.closed || !state.has_room(&message) {
            return false;
        }
        state.bytes += message.len();
        state.messages.push_back(message);
        with(&mut state);
        self.ready.notify_all();
        true
    }

    /// Show `workspace`, in place of one that still waits. Nothing is sent
    /// when it is what the phone has already.
    pub(crate) fn show(&self, workspace: &Arc<[u8]>) {
        let mut state = lock(&self.state);
        if !state.closed {
            state.newest = (state.shown.as_ref() != Some(workspace)).then(|| workspace.clone());
            self.ready.notify_all();
        }
    }

    /// Send the next workspace even when the phone has it already.
    pub(crate) fn show_again(&self) {
        lock(&self.state).shown = None;
    }

    /// Whether one more pane may be open, or `pane` is already.
    pub(crate) fn has_room(&self, pane: u64) -> bool {
        let state = lock(&self.state);
        state.views.has(pane) || state.views.len() < MAX_TERMS
    }

    /// Send `reply`, which has `screen` in it, and from then on what is shown
    /// of `pane` after it. As with [`send`](Self::send), `false` when it is
    /// not taken.
    pub(crate) fn open_term(&self, reply: Vec<u8>, pane: u64, screen: Arc<TermScreen>) -> bool {
        self.reply_and(reply, |state| state.views.begin(pane, screen))
    }

    /// Send nothing more of `pane`.
    pub(crate) fn close_term(&self, pane: u64) {
        lock(&self.state).views.close(pane);
    }

    /// Show `screen` in the view `number`, which is the revision of the screen
    /// it was opened with. One that is closed takes nothing.
    pub(crate) fn show_term(&self, number: u64, screen: &Arc<TermScreen>) {
        lock(&self.state).views.show(number, screen);
        self.ready.notify_all();
    }

    /// Say why the view `number` ends, after its last screen.
    pub(crate) fn end_term(&self, number: u64, status: TermStatus) {
        lock(&self.state).views.end(number, status);
        self.ready.notify_all();
    }

    /// Whether one more conversation may be open, or that of `whose` is already.
    pub(crate) fn has_agent_room(&self, whose: &Whose) -> bool {
        let most = if whose.sub.is_some() { MAX_AGENT_SUBS } else { MAX_AGENTS };
        lock(&self.state).agents.has_room_among(whose, most, |other| other.sub.is_some() == whose.sub.is_some())
    }

    /// The same as [`open_term`](Self::open_term) for the conversation of
    /// `whose`.
    pub(crate) fn open_agent(&self, reply: Vec<u8>, whose: Whose, moment: Arc<Moment>) -> bool {
        self.reply_and(reply, |state| state.agents.begin(whose, moment))
    }

    pub(crate) fn close_agent(&self, whose: &Whose) {
        lock(&self.state).agents.close(whose);
    }

    /// Show the conversation of `whose`, unless it is not open or this is not
    /// the newest of it.
    pub(crate) fn show_agent(&self, whose: &Whose, moment: &Arc<Moment>) {
        lock(&self.state).agents.show(whose, moment);
        self.ready.notify_all();
    }

    /// The same as [`has_agent_room`](Self::has_agent_room) for a topic.
    pub(crate) fn has_topic_room(&self, topic: &Topic) -> bool {
        lock(&self.state).topics.has_room(topic, MAX_WATCHED)
    }

    /// Send `reply`, after it `shot`, also when the phone has the same already,
    /// and from then on what is shown of `topic`.
    pub(crate) fn open_topic(&self, reply: Vec<u8>, topic: Topic, shot: Arc<Shot>) -> bool {
        self.reply_and(reply, |state| state.topics.begin_with(topic, shot))
    }

    /// Send `reply`, and from then on what is shown of `topic` that is newer than
    /// `revision`.
    pub(crate) fn expect_topic(&self, reply: Vec<u8>, topic: Topic, revision: u64) -> bool {
        self.reply_and(reply, |state| state.topics.expect(topic, revision))
    }

    pub(crate) fn close_topic(&self, topic: &Topic) {
        lock(&self.state).topics.close(topic);
    }

    pub(crate) fn show_topic(&self, topic: &Topic, shot: &Arc<Shot>) {
        lock(&self.state).topics.show(topic, shot);
        self.ready.notify_all();
    }

    /// Send `reply`, and from then on every note on `board` and on those after
    /// it.
    pub(crate) fn open_notes(&self, reply: Vec<u8>, board: Arc<Board>) -> bool {
        self.reply_and(reply, |state| state.notes = Some(Reading::new(board)))
    }

    pub(crate) fn show_notes(&self, board: &Arc<Board>) {
        if let Some(notes) = &mut lock(&self.state).notes {
            notes.show(board);
        }
        self.ready.notify_all();
    }

    /// Whether nobody gets anything more: the connection is over.
    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }

    /// Take nothing more, and end once the messages that wait are sent.
    pub(crate) fn finish(&self) {
        self.close(false);
    }

    /// End now, and drop what waits.
    pub(crate) fn abandon(&self) {
        self.close(true);
    }

    fn close(&self, drop: bool) {
        let mut state = lock(&self.state);
        state.closed = true;
        state.newest = None;
        state.views.clear();
        state.agents.clear();
        state.topics.clear();
        state.notes = None;
        if drop {
            state.messages.clear();
            state.bytes = 0;
        }
        self.ready.notify_all();
    }

    fn next(&self, idle: Option<Duration>) -> Next {
        let mut state = lock(&self.state);
        let mut waited = false;
        loop {
            if let Some(message) = state.messages.pop_front() {
                state.bytes -= message.len();
                return Next::Message(message);
            }
            if let Some(workspace) = state.newest.take() {
                state.shown = Some(workspace.clone());
                return Next::Workspace(workspace);
            }
            if let Some(due) = state.watched() {
                return due;
            }
            if state.closed {
                return Next::End;
            }
            if waited && idle.is_some() {
                return Next::Idle;
            }
            // Woken for nothing, it says so a little early, which is harmless.
            state = wait(&self.ready, state, idle);
            waited = true;
        }
    }

    /// Send what comes until there is an end to it. With `idle`, whenever
    /// nothing was sent for that long, what its function gives.
    pub(crate) fn run(&self, stream: &TcpStream, sealer: &mut Sealer, patience: Duration, idle: Option<(Duration, &dyn Fn() -> Vec<u8>)>) -> io::Result<()> {
        stream.set_write_timeout(Some(patience))?;
        let mut to = stream;
        loop {
            match self.next(idle.map(|(time, _)| time)) {
                Next::Message(message) => sealer.send(&mut to, &message)?,
                Next::Workspace(workspace) => sealer.send(&mut to, &workspace)?,
                // What changed is found out here, with no lock held.
                Next::Term(due) => sealer.send(&mut to, &wire::bytes(&due.message()))?,
                Next::Agent(Later { key: Whose { pane, sub }, from, to: moment }) => {
                    if let Some(from) = from {
                        let news = news(&from, &moment);
                        let message = match sub {
                            None => FromMac::Agent { pane, news },
                            Some(item) => FromMac::AgentSub { pane, item, news },
                        };
                        sealer.send(&mut to, &wire::bytes(&message))?;
                    }
                }
                Next::Topic(shot) => sealer.send(&mut to, &wire::bytes(&shot.message))?,
                Next::Note(note) => sealer.send(&mut to, &wire::bytes(&FromMac::Note { note }))?,
                Next::Idle => sealer.send(&mut to, &idle.map(|(_, message)| message()).unwrap_or_default())?,
                Next::End => return Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_waits_is_bounded_by_its_bytes_too() {
        let outbox = Outbox::default();
        let large = || vec![0; MAX_WAITING_BYTES / 4];
        assert!((0..4).all(|_| outbox.send(large())));
        assert!(!outbox.send(vec![0]), "a phone that reads nothing");
        assert!(matches!(outbox.next(None), Next::Message(_)));
        assert!(outbox.send(large()) && !outbox.send(vec![0]));
        // One message can always wait, and so can many small ones.
        let outbox = Outbox::default();
        assert!(outbox.send(vec![0; MAX_WAITING_BYTES + 1]));
        let outbox = Outbox::default();
        assert_eq!((0..=MAX_WAITING).filter(|_| outbox.send(vec![0])).count(), MAX_WAITING);
    }
}
