//! A new session from a phone: what it can choose, and what its choice comes to. The tab
//! is opened in `app::remote::sessions`.
//!
//! A phone names a folder by an id, which is looked for among those that are open right
//! then: no text of a phone is ever a path.

use std::path::PathBuf;
use std::time::Instant;

use nyx_agents::{Agent, offer, start};
use nyx_remote::{NewSession, SessionFolder, SessionModel, SessionOptions, SessionProgram};

use super::host::{Event, Link, OPENING};
use super::repos::id;
use super::saying::clean;
use super::starting::Start;
use crate::agents::commands::Place;
use crate::instance;

const SHELL: &str = "shell";
const AGENTS: [Agent; 2] = [Agent::Claude, Agent::Codex];

const NO_FOLDER: &str = "this folder is not open on the Mac any more: choose another one";
const NO_PROGRAM: &str = "NyX does not start this program: choose one that it offers";
const NO_MODEL: &str = "NyX does not offer this model for a new session";
const NO_EFFORT: &str = "NyX does not offer this effort for a new session";
const NO_MODE: &str = "NyX does not offer this mode for a new session";
const PLAIN: &str = "a shell takes no model, no effort and no mode";
const NO_PROMPT: &str = "a shell takes no prompt: it would run it";
const NO_COMMAND: &str = "the agent would run what begins with ! in a shell: say it in words, or type it in the conversation";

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

    /// Those of `read` that are not known come after those that are: nothing says when an
    /// agent ran with them last.
    pub fn add(&mut self, read: impl IntoIterator<Item = (Agent, String)>) {
        for (agent, id) in read {
            if self.of(agent).count() < MODELS && !self.has(agent, &id) {
                self.0.push((agent, id));
            }
        }
    }

    fn has(&self, agent: Agent, id: &str) -> bool {
        self.of(agent).any(|known| known == id)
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
    let prompt = new.prompt.as_deref().map(clean).filter(|prompt| !prompt.trim().is_empty());
    if new.program == SHELL {
        if new.model.is_some() || new.effort.is_some() || new.mode.is_some() {
            return Err(PLAIN.into());
        }
        return match prompt {
            Some(_) => Err(NO_PROMPT.into()),
            None => Ok(Session { start: Start { folder, line: String::new() }, first: None }),
        };
    }
    let agent = agent_of(new).ok_or(NO_PROGRAM)?;
    if prompt.as_ref().is_some_and(|prompt| prompt.trim_start().starts_with('!')) {
        return Err(NO_COMMAND.into());
    }
    let (model, effort, mode) = (new.model.as_deref(), new.effort.as_deref(), new.mode.as_deref());
    if model.is_some_and(|model| !open.models.has(agent, model)) {
        return Err(NO_MODEL.into());
    }
    if effort.is_some_and(|effort| !offer::efforts().contains(&effort)) {
        return Err(NO_EFFORT.into());
    }
    if mode.is_some_and(|mode| !offer::modes(agent).contains(&mode)) {
        return Err(NO_MODE.into());
    }
    let info = offer::chosen(agent, model, effort, mode).ok_or(NO_MODEL)?;
    Ok(Session { start: Start { folder, line: start::like(agent, &info) }, first: prompt.map(|text| First { agent, text }) })
}

fn agent_of(new: &NewSession) -> Option<Agent> {
    AGENTS.into_iter().find(|agent| agent.program() == new.program)
}

/// What is told when `starting` agents were not started yet and `waiting` others not told
/// their first prompt, and the remote is turned off.
pub fn dropped(starting: usize, waiting: usize) -> Option<String> {
    let agents = match starting {
        0 => None,
        1 => Some("The agent was not started".to_string()),
        _ => Some(format!("{starting} agents were not started")),
    };
    let prompts = match waiting {
        0 => None,
        1 => Some("The first prompt was not sent".to_string()),
        _ => Some(format!("{waiting} first prompts were not sent")),
    };
    let what: Vec<String> = [agents, prompts].into_iter().flatten().collect();
    (!what.is_empty()).then(|| format!("{}: phones cannot reach NyX any more", what.join(". ")))
}

impl Link {
    /// Reads what the agents run with that do not say it. That can take seconds. The app
    /// remembers it: it can be chosen also when that agent is gone.
    fn read_models(&self, open: &mut Open) {
        let model = |(pane, agent)| Some((agent, self.talks.runs_with(pane)?.model_id?));
        let read: Vec<(Agent, String)> = std::mem::take(&mut open.unsaid).into_iter().filter_map(model).collect();
        if !read.is_empty() {
            open.models.add(read.clone());
            self.tell(Event::Models(read));
        }
    }

    pub(super) fn session_options_now(&self) -> Result<SessionOptions, String> {
        let mut open = self.ask(instance::ANSWER_WAIT, Event::Open)?;
        self.read_models(&mut open);
        Ok(options(&open))
    }

    pub(super) fn start_session(&self, new: &NewSession) -> Result<u64, String> {
        // From here on: who asked gives up after a while, and may ask again.
        let asked = Instant::now();
        let mut open = self.ask(instance::ANSWER_WAIT, Event::Open)?;
        if let (Some(agent), Some(model)) = (agent_of(new), new.model.as_deref())
            && !open.models.has(agent, model)
        {
            self.read_models(&mut open);
        }
        let session = wanted(new, &open)?;
        if let Some(first) = &session.first {
            self.is_whole_there(Place::new(first.agent, session.start.folder.clone()), &first.text)?;
        }
        let window = new.window;
        self.ask(OPENING.saturating_sub(asked.elapsed()), |reply| Event::NewSession { window, session, asked, reply })?
    }
}

#[cfg(test)]
mod tests;
