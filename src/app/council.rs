//! Councils in the app: what came for one goes to `crate::council`, which asks the panes
//! what it has to know of them, and what it wants done to them is done here. Nothing of
//! this is made before somebody asks for a Council and the settings have `preview = true`.
//!
//! Nothing here writes to a terminal. An agent is told something by its own hook, by an
//! answer it waits for, or by `codex queue`.

mod panes;
mod starting;

use std::sync::Arc;

use super::*;
use crate::council::{self, Councils, Event, Hook, Now, Out, Seated};
use crate::instance::agent::{Ask, Body, Runs, Told};
use crate::instance::council::Way;
use panes::Panes;

/// The Councils of this NyX.
#[derive(Default)]
pub(crate) struct Council {
    /// Which panes have a seat, for the thread that takes requests.
    pub(crate) seated: Seated,
    /// None until the first request. Taken out while it works.
    councils: Option<Box<Councils>>,
}

/// What hands a request for a Council to the event loop.
pub(crate) fn takes(proxy: EventLoopProxy<UserEvent>) -> instance::council::Take {
    Arc::new(move |call| {
        let event = match call {
            instance::council::Call::Asked(ask, line) => Event::Asked(ask, line),
            instance::council::Call::Left(id) => Event::Left(id),
        };
        proxy.send_event(UserEvent::Council(event)).is_ok()
    })
}

impl App {
    /// Something came for a Council: a request, or word from one of its threads. What it
    /// changes is written down first, then it is so, then it is answered, and then follows
    /// what comes of it.
    pub(super) fn council_request(&mut self, event: Event) {
        if self.council.councils.is_none() {
            let Event::Asked(ask, line) = event else { return };
            if !self.config.council.preview {
                return council::off(ask.way, line);
            }
            // Nobody has a seat in a NyX that has just begun.
            if ask.way == Way::Wake {
                return council::off(ask.way, line);
            }
            let Some(root) = instance::state_dir().map(|dir| dir.join("councils")) else {
                return line.answer(&nyx_council::Refusal::new(nyx_council::Code::CannotSave, "There is no folder for the data of NyX.").json());
            };
            let proxy = self.proxy.clone();
            let tell = Arc::new(move |event| drop(proxy.send_event(UserEvent::Council(event))));
            let mut councils = Councils::new(root, self.council.seated.clone(), Arc::new(council::bell::Real), tell);
            councils.offer(self.config.council.offers());
            self.council.councils = Some(Box::new(councils));
            return self.council_request(Event::Asked(ask, line));
        }
        self.with_councils(|councils, now, panes| councils.hear(event, now, panes));
    }

    /// Lets the Councils work, if there are any, and does what they want done.
    fn with_councils<T>(&mut self, work: impl FnOnce(&mut Councils, Now, &Panes) -> T) -> Option<T> {
        let mut councils = self.council.councils.take()?;
        let came = work(&mut councils, Now::new(), &Panes(self));
        let out = councils.take_out();
        self.council.councils = Some(councils);
        for Out::Start { council, key, agent, folder, sentence, twin } in out {
            let pane = self.start_seat(agent, folder, &sentence, twin).inspect_err(|why| self.say(format!("An agent was not started: {why}"))).ok();
            if let Some(councils) = &mut self.council.councils {
                councils.started(&council, &key, pane, sentence);
            }
        }
        Some(came)
    }

    /// Answers a hook of the agent in a pane. One with a seat may be told that there is
    /// news; every other is told what it always was.
    pub(super) fn council_told(&mut self, ask: &Ask, answer: instance::Answer, reply: std::sync::mpsc::SyncSender<instance::Answer>) {
        if matches!(ask.body, Body::Shown(_)) {
            // Also when it shows what it did: one that is to be woken waits for that.
            self.council_changed(ask.pane);
        }
        let gone = answer.as_ref().is_ok_and(|body| *body == Told::Gone.body());
        let (Body::Event(event), true, true) = (&ask.body, gone, self.council.seated.has(ask.pane)) else {
            return drop(reply.try_send(answer));
        };
        let shell = self.panes.get(&ask.pane).and_then(|pane| pane.pty.live_shell_pid());
        let Some(Runs::Agent(process)) = shell.and_then(|shell| ask.from.runs(shell)) else {
            return drop(reply.try_send(answer));
        };
        let say: council::Say = council::Say::to(move |says| reply.try_send(Ok(says.map_or(Told::Gone, Told::Decision).body())).is_ok());
        let hook = Hook { pane: ask.pane, event, process, goes_on: ask.goes_on };
        self.with_councils(|councils, now, panes| councils.hook(&hook, now, panes, say));
    }

    /// Something of the agent in pane `id` is different.
    pub(super) fn council_changed(&mut self, id: u64) {
        self.with_councils(|councils, now, panes| councils.changed(id, now, panes));
    }

    pub(super) fn council_closed(&mut self, id: u64) {
        self.with_councils(|councils, now, panes| councils.closed(id, now, panes));
    }

    /// Does what is due by now, and says when to look again.
    pub(super) fn council_due(&mut self, _: Instant) -> Option<Instant> {
        self.with_councils(|councils, now, panes| councils.due(now, panes)).flatten()
    }
}
