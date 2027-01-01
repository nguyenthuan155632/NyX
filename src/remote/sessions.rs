//! A new session from a phone: what it can choose, and what its choice comes to. The tab
//! is opened in `app::remote::sessions`.
//!
//! A phone names a folder by an id, which is looked for among those that are open right
//! then: no text of a phone is ever a path.

use std::path::PathBuf;
use std::time::Instant;

use nyx_agents::{Agent, offer, start};
use nyx_remote::{NewSession, SessionFolder, SessionModel, SessionOptions, SessionProgram};

use super::host::{Event, Link};
use super::repos::id;
use super::starting::Start;
use crate::agents::commands::Place;
use crate::instance;
use crate::pilot::payload::Payload;

const SHELL: &str = "shell";
const AGENTS: [Agent; 2] = [Agent::Claude, Agent::Codex];

const NO_FOLDER: &str = "this folder is not open on the Mac any more: choose another one";
const NO_PROGRAM: &str = "NyX does not start this program: choose one that it offers";
const NO_MODEL: &str = "NyX does not offer this model for a new session";
const NO_EFFORT: &str = "NyX does not offer this effort for a new session";
const NO_MODE: &str = "NyX does not offer this mode for a new session";
const PLAIN: &str = "a shell takes no model, no effort and no mode";
const NO_PROMPT: &str = "a shell takes no prompt: it would run it";

/// Most models of one agent that are remembered.
const MODELS: usize = 20;

/// The models that agents ran with since NyX started, the newest first. There is no list
/// of those an agent has: what was not seen is not offered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Models(Vec<(Agent, String)>);

impl Models {
    /// `agent` runs with the model `id`.
    pub fn saw(&mut self, agent: Agent, id: &str) {
        let is = |(of, known): &(Agent, String)| *of == agent && known == id;
        // Said with everything that an agent does.
        if self.0.iter().find(|(of, _)| *of == agent).is_some_and(is) {
            return;
        }
        self.0.retain(|known| !is(known));
        self.0.insert(0, (agent, id.into()));
        let mut left = MODELS;
        self.0.retain(|(of, _)| *of != agent || left.checked_sub(1).inspect(|less| left = *less).is_some());
    }

    fn of(&self, agent: Agent) -> impl Iterator<Item = &str> {
        self.0.iter().filter(move |(of, _)| *of == agent).map(|(_, id)| id.as_str())
    }
}

/// What the windows know of it at this moment.
#[derive(Clone, Debug, Default)]
pub struct Open {
    /// The folders of the panes that a phone may see, tab for tab.
    pub folders: Vec<PathBuf>,
    pub models: Models,
    /// The panes of agents that do not say their model: their transcripts may.
    pub unsaid: Vec<(u64, Agent)>,
}

/// What a tab is opened with.
#[derive(Debug, PartialEq, Eq)]
pub struct Session {
    /// The line is empty for a shell alone.
    pub start: Start,
    pub first: Option<First>,
}

/// What an agent is told first.
#[derive(Debug, PartialEq, Eq)]
pub struct First {
    pub agent: Agent,
    pub text: String,
}

/// The folders in which a session can begin, by their ids: those that are open, and above
/// each the top of its repository.
fn places(open: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut places: Vec<(String, PathBuf)> = Vec::new();
    for folder in open {
        for place in [Some(folder.clone()), crate::gitpanel::root_of(folder)].into_iter().flatten() {
            if place.is_dir() && places.iter().all(|(_, known)| *known != place) {
                places.push((id(&place), place));
            }
        }
    }
    places
}

pub fn options(open: &Open) -> SessionOptions {
    let words = |all: &[&str]| all.iter().map(|word| word.to_string()).collect();
    let agents = AGENTS.map(|agent| SessionProgram {
        program: agent.program().into(),
        models: open.models.of(agent).map(|id| SessionModel { id: id.into(), name: offer::model_name(id) }).collect(),
        efforts: words(offer::efforts()),
        modes: words(&offer::modes(agent)),
    });
    let folders = places(&open.folders).into_iter().map(|(id, path)| SessionFolder { id, label: crate::app::tilde(&path) });
    let shell = SessionProgram { program: SHELL.into(), ..SessionProgram::default() };
    SessionOptions { folders: folders.collect(), programs: [shell].into_iter().chain(agents).collect() }
}

/// What `new` comes to, or why there is no such session. Everything in it has to be among
/// the [`options`] of this moment.
pub fn wanted(new: &NewSession, open: &Open) -> Result<Session, String> {
    let folder = places(&open.folders).into_iter().find(|(id, _)| *id == new.folder).map(|(_, path)| path).ok_or(NO_FOLDER)?;
    let prompt = new.prompt.as_deref().filter(|prompt| !Payload::plain(prompt).text().trim().is_empty());
    if new.program == SHELL {
        if new.model.is_some() || new.effort.is_some() || new.mode.is_some() {
            return Err(PLAIN.into());
        }
        return match prompt {
            Some(_) => Err(NO_PROMPT.into()),
            None => Ok(Session { start: Start { folder, line: String::new() }, first: None }),
        };
    }
    let agent = AGENTS.into_iter().find(|agent| agent.program() == new.program).ok_or(NO_PROGRAM)?;
    let (model, effort, mode) = (new.model.as_deref(), new.effort.as_deref(), new.mode.as_deref());
    if model.is_some_and(|model| open.models.of(agent).all(|known| known != model)) {
        return Err(NO_MODEL.into());
    }
    if effort.is_some_and(|effort| !offer::efforts().contains(&effort)) {
        return Err(NO_EFFORT.into());
    }
    if mode.is_some_and(|mode| !offer::modes(agent).contains(&mode)) {
        return Err(NO_MODE.into());
    }
    let info = offer::chosen(agent, model, effort, mode).ok_or(NO_MODEL)?;
    Ok(Session { start: Start { folder, line: start::like(agent, &info) }, first: prompt.map(|text| First { agent, text: text.into() }) })
}

impl Link {
    fn open(&self) -> Result<Open, String> {
        let mut open = self.ask(instance::ANSWER_WAIT, Event::Open)?;
        for (pane, agent) in std::mem::take(&mut open.unsaid) {
            if let Some(id) = self.talks.runs_with(pane).and_then(|info| info.model_id) {
                open.models.saw(agent, &id);
            }
        }
        Ok(open)
    }

    pub(super) fn session_options_now(&self) -> Result<SessionOptions, String> {
        Ok(options(&self.open()?))
    }

    pub(super) fn start_session(&self, new: &NewSession) -> Result<u64, String> {
        let session = wanted(new, &self.open()?)?;
        if let Some(first) = &session.first {
            self.is_whole_there(Place::new(first.agent, session.start.folder.clone()), &first.text)?;
        }
        let (window, asked) = (new.window, Instant::now());
        self.ask(instance::ANSWER_WAIT, |reply| Event::NewSession { window, session, asked, reply })?
    }
}

#[cfg(test)]
mod tests;
