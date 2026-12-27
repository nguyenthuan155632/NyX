//! What a phone does with an agent: it reads the conversation (see
//! `crate::agents::talks`), says something to it and answers what it asks. The
//! hook of Claude Code fetches its answer; for Codex the keys are typed, in one
//! step with the check that this is still what it asks.

use nyx_agents::Decision;
use nyx_agents::answer::Typed;
use nyx_agents::state::AskKind;
use nyx_remote::{AgentAnswer, AgentChange, Server};

use super::*;
use crate::agents::talks::Viewers;
use crate::agents::commands::At;
use crate::agents::{How, KEPT, told};
use crate::pilot::destination::{AgentKind, Held, recheck};
use crate::remote::host::{Reply, TYPING, too_late};

/// How long after Escape a text can go into the prompt of Codex.
const CLOSES: Duration = Duration::from_millis(500);

const NO_AGENT: &str = "there is no agent in this pane";

/// Keys on their way to Codex.
pub(super) struct Keys {
    pane: u64,
    what: What,
    at: Instant,
    asked: Instant,
    reply: Reply,
}

enum What {
    Answer { ask: String, typed: Typed },
    Say(String),
}

/// The phones, while the server is there.
struct Phones(Arc<Server>);

impl Viewers for Phones {
    fn is_open(&self, pane: u64, sub: Option<&str>) -> bool {
        sub.map_or_else(|| self.0.agent_is_open(pane), |item| self.0.agent_sub_is_open(pane, item))
    }

    fn changed(&self, pane: u64, sub: Option<&str>, change: AgentChange) {
        match sub {
            None => self.0.agent_changed(pane, change),
            Some(item) => self.0.agent_sub_changed(pane, item, change),
        }
    }
}

/// Reads the open conversations until `link` ends or the server is gone.
pub(super) fn follow(link: &Arc<Link>, server: &Arc<Server>) -> std::io::Result<()> {
    let (link, server) = (link.clone(), Arc::downgrade(server));
    let work = move || link.talks.run(|| server.upgrade().map(Phones));
    std::thread::Builder::new().name("nyx-remote-agents".into()).spawn(work).map(drop)
}

impl App {
    /// Someone could answer from a phone.
    pub(in crate::app) fn phones_can_answer(&self) -> bool {
        self.remote.running.is_some()
    }

    pub(in crate::app) fn post_agent(&self, id: u64) {
        if let Some(running) = &self.remote.running {
            running.link.talks.post(id, self.agent_posted(id));
        }
    }

    /// A text from a phone went to the agent in pane `id`, with Return. While that works
    /// its transcript may say only that something waits.
    pub(super) fn agent_got(&self, id: u64, text: String) {
        if let Some(running) = &self.remote.running {
            running.link.talks.sent(id, text, crate::agents::millis());
        }
    }

    pub(super) fn post_agents(&self) {
        self.agents.panes().for_each(|id| self.post_agent(id));
    }

    pub(super) fn agent_answer_from_phone(&mut self, id: u64, ask: String, answer: AgentAnswer, asked: Instant, reply: Reply) {
        let current = self.agents.of(id).and_then(|known| known.state.ask.as_ref()).filter(|current| current.id == ask);
        let decision = match (answer, current.map(|ask| &ask.kind)) {
            (AgentAnswer::Approve, _) => Decision::Approve,
            (AgentAnswer::Deny, _) => Decision::Deny { message: None },
            (AgentAnswer::Choose(place), Some(AskKind::Choice { options })) => match options.get(place as usize) {
                Some(option) => Decision::Choose { label: option.label.clone() },
                None => return drop(reply.try_send(Err("this is none of the answers offered".into()))),
            },
            // It is refused by its id, or as no answer to a permission.
            (AgentAnswer::Choose(_), _) => Decision::Choose { label: String::new() },
        };
        self.decide(id, ask, &decision, asked, reply);
    }

    fn decide(&mut self, id: u64, ask: String, decision: &Decision, asked: Instant, reply: Reply) {
        if too_late(asked, TYPING, Instant::now()) {
            return drop(reply.try_send(Err(instance::BUSY.into())));
        }
        match self.agents.answer(id, &ask, decision, &reply, Instant::now()) {
            // The hook asks for it within a moment.
            Ok(How::Fetched) => {}
            Ok(How::Typed(typed, at)) => self.remote.keys.push(Keys { pane: id, what: What::Answer { ask, typed }, at, asked, reply }),
            Err(why) => drop(reply.try_send(Err(why))),
        }
    }

    /// The agent in pane `id`, for what can be typed to it.
    pub(super) fn agent_at(&self, id: u64) -> Result<At, String> {
        if self.agents.is_kept(id) {
            return Err(KEPT.into());
        }
        let pane = self.pane_that_reads(id)?;
        let known = self.agents.of(id);
        Ok(At {
            held: Held::of(&pane.pty).ok_or(NO_AGENT)?,
            cwd: pane.cwd.clone(),
            transcript: known.and_then(|known| Some((known.state.agent, known.transcript()?))),
            asks: known.is_some_and(|known| known.state.ask.is_some()),
        })
    }

    /// Something the person says to the agent in pane `id`: the answer to what
    /// it asks, or its next request.
    pub(super) fn agent_reply_from_phone(&mut self, id: u64, text: &str, asked: Instant, reply: Reply) {
        if text.trim().is_empty() {
            return drop(reply.try_send(Err("the text is empty".into())));
        }
        match self.agents.takes(id) {
            Err(why) => drop(reply.try_send(Err(why.into()))),
            Ok(Some(ask)) => {
                let ask = ask.id.clone();
                self.decide(id, ask, &Decision::Reply { text: text.into() }, asked, reply);
            }
            Ok(None) if matches!(self.agent_to_answer(id), Ok(Some(_))) => self.type_for_phone(id, text, asked, reply),
            // A shell would run it.
            Ok(None) => drop(reply.try_send(Err(NO_AGENT.into()))),
        }
    }

    /// An answer for what waits in pane `id`, from a phone that knows only the
    /// question.
    pub(super) fn answer_from_phone(&mut self, id: u64, text: &str, asked: Instant, reply: Reply) {
        match self.agents.takes(id) {
            Err(why) => drop(reply.try_send(Err(why.into()))),
            Ok(Some(ask)) => {
                let (id_of, decision) = (ask.id.clone(), told::typed(ask, text));
                self.decide(id, id_of, &decision, asked, reply);
            }
            Ok(None) => self.type_for_phone(id, text, asked, reply),
        }
    }

    /// Types what is due. When there is more to do.
    pub(super) fn keys_due(&mut self, now: Instant) -> Option<Instant> {
        for keys in self.remote.keys.extract_if(.., |keys| keys.at <= now).collect::<Vec<_>>() {
            self.press_keys(keys, now);
        }
        self.remote.keys.iter().map(|keys| keys.at).chain(self.agents.due(now)).min()
    }

    fn press_keys(&mut self, keys: Keys, now: Instant) {
        let Keys { pane, what, asked, reply, .. } = keys;
        if too_late(asked, TYPING, now) {
            return drop(reply.try_send(Err(instance::BUSY.into())));
        }
        let (ask, typed) = match what {
            What::Say(text) => return self.type_for_phone(pane, &text, asked, reply),
            What::Answer { ask, typed } => (ask, typed),
        };
        if let Err(why) = self.type_keys(pane, &ask, typed.keys) {
            return drop(reply.try_send(Err(why)));
        }
        if self.agents.typed(pane, &ask, crate::agents::millis()) {
            self.agent_changed(pane, true);
        }
        match typed.then {
            Some(text) => self.remote.keys.push(Keys { pane, what: What::Say(text), at: now + CLOSES, asked, reply }),
            None => drop(reply.try_send(Ok(()))),
        }
    }

    /// Types `keys` for question `ask`, if it is still asked and Codex is what
    /// reads them.
    fn type_keys(&self, id: u64, ask: &str, keys: &'static [u8]) -> Result<(), String> {
        self.agents.may_type(id, ask)?;
        let to = self.agent_to_answer(id)?.filter(|to| to.job.kind == AgentKind::Codex).ok_or(NO_AGENT)?;
        let pane = self.panes.get(&id).ok_or(NO_AGENT)?;
        recheck(&pane.pty, to.job).map_err(|why| requests::refused(to, why))?;
        pane.pty.write(keys).map_err(|_| "Codex is not reading what is typed".into())
    }
}
