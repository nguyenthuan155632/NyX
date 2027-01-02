//! Who speaks. The identity of a request comes from the client program around the agent,
//! and never from what a model wrote: a model can put any text into a command, and cannot
//! choose the parents of its process or what Codex writes around a call of a tool.
//!
//! A [`Binding`] ties such an identity to a seat. It is in memory only: it is over when
//! NyX, the process, the session or the seat is.

use nyx_council::{AgentKind, Sure};

use super::world::World;
use crate::instance::agent::{Process, Runs};
use crate::instance::council::{Ask, Way};
use crate::pilot::kinds::AgentKind as Program;

/// By what a session is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Via {
    /// Claude Code: each session is a process, and its commands are its children.
    Process { agent: Process },
    /// Codex: its tool server, which it starts for one session, and the thread it names in
    /// each call. The server is not known before the first one.
    Server { server: Option<Process>, thread: String },
    /// Codex without the tool: what a command in its shell says it is, which it could set
    /// as it likes.
    Word { thread: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub via: Via,
    pub sure: Sure,
    pub pane: u64,
    /// The program in the terminal. When it is gone, so is the session.
    pub process: Option<Process>,
}

/// An agent that asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asks {
    pub agent: AgentKind,
    pub via: Via,
    pub sure: Sure,
    /// The pane that has its session on the screen.
    pub pane: Option<u64>,
    /// Its client says that it is a subagent.
    pub helper: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    /// A shell of a pane, and no agent above it.
    Person(u64),
    Agent(Asks),
    /// An agent that another one runs, as `claude -p` in a script.
    Nested,
    /// It cannot be placed.
    Nobody,
}

/// Who sent `ask` to this NyX, which is process `own`.
pub fn who(ask: &Ask, own: u32, world: &dyn World) -> Who {
    if ask.way == Way::Tool {
        return of_tool(ask, world).map_or(Who::Nobody, Who::Agent);
    }
    let Some((pane, shell)) = ask.pane.filter(|(pid, _)| *pid == own).and_then(|(_, pane)| Some((pane, world.shell(pane)?))) else { return Who::Nobody };
    let process = match ask.from.runs(shell) {
        None => return Who::Nobody,
        Some(Runs::Nested) => return Who::Nested,
        Some(Runs::Agent(None)) => return Who::Person(pane),
        Some(Runs::Agent(Some(process))) => process,
    };
    let program = ask.from.line.iter().chain(&ask.from.shows).find_map(|(_, agent)| agent.filter(|(_, is)| *is == process)).map(|(program, _)| program);
    match (program, &ask.said.thread) {
        (Some(Program::Claude), _) => Who::Agent(Asks { agent: AgentKind::Claude, via: Via::Process { agent: process }, sure: Sure::Process, pane: Some(pane), helper: false }),
        (Some(Program::Codex), Some(thread)) => {
            let shows = shown(thread, world).filter(|shown| *shown == pane);
            Who::Agent(Asks { agent: AgentKind::Codex, via: Via::Word { thread: thread.clone() }, sure: Sure::Typed, pane: shows, helper: ask.said.helper })
        }
        // Codex did not say which session it is.
        _ => Who::Nobody,
    }
}

/// A call of the tool. Its server has to be a child of a Codex: one that a command started
/// has a shell or another agent there, and could be told any thread.
fn of_tool(ask: &Ask, world: &dyn World) -> Option<Asks> {
    let server = ask.sender?;
    let [(pid, None), (_, Some((Program::Codex, _))), ..] = ask.from.line[..] else { return None };
    if pid != server.pid {
        return None;
    }
    let thread = ask.said.thread.clone()?;
    let pane = shown(&thread, world);
    Some(Asks { agent: AgentKind::Codex, via: Via::Server { server: Some(server), thread }, sure: Sure::Client, pane, helper: ask.said.helper })
}

/// The pane in which a Codex shows `thread`.
pub fn shown(thread: &str, world: &dyn World) -> Option<u64> {
    world.panes().into_iter().find(|pane| {
        let sits = world.sits(*pane);
        sits.is_some_and(|sits| sits.agent == AgentKind::Codex && sits.session.as_deref() == Some(thread) && sits.process.is_none_or(Process::runs))
    })
}

/// If a request is of a session that is bound already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holds {
    No,
    Yes(Sure),
    /// The same thread by another server than before. It counts if the old one is gone and
    /// the pane still shows the thread.
    NewServer,
    /// The same thread, which was known by its own word only, and now says it itself.
    Surer,
}

impl Binding {
    pub fn holds(&self, asks: &Asks) -> Holds {
        match (&self.via, &asks.via) {
            (Via::Process { agent }, Via::Process { agent: other }) if agent == other => Holds::Yes(self.sure.min(asks.sure)),
            (Via::Server { server, thread }, Via::Server { server: other, thread: name }) if thread == name => match server {
                Some(server) if Some(server) == other.as_ref() => Holds::Yes(self.sure.min(asks.sure)),
                _ => Holds::NewServer,
            },
            (Via::Word { thread }, Via::Server { thread: name, .. }) if thread == name => Holds::Surer,
            (Via::Word { thread } | Via::Server { thread, .. }, Via::Word { thread: name }) if thread == name => Holds::Yes(Sure::Typed),
            _ => Holds::No,
        }
    }

    /// If the new server of the thread may take the place of the old one.
    pub fn may_follow(&self, asks: &Asks) -> bool {
        let gone = match &self.via {
            Via::Server { server: Some(server), .. } => !server.runs(),
            _ => true,
        };
        gone && asks.pane == Some(self.pane)
    }

    /// If its program has ended.
    pub fn is_gone(&self) -> bool {
        self.process.is_some_and(|process| !process.runs())
    }
}

#[cfg(test)]
mod tests;
