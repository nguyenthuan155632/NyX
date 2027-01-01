//! A new session from a phone: what it can choose, and what its choice comes to. The tab
//! is opened in `app::remote::sessions`.
//!
//! A phone names a folder by an id, which is looked for among those that are offered right
//! then: those that are open, and those in the folders with projects (see `workspaces`). No
//! text of a phone for a session is ever a path.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use nyx_agents::{Agent, offer, start};
use nyx_remote::{NewSession, SessionFolder, SessionOptions, SessionProgram, WorkspaceParent};

use super::host::{Event, Link, OPENING};
use super::models::{self, Models, Named, is_offered};
use super::repos::id;
use super::saying::clean;
use super::starting::Start;
use super::workspaces::looking::{Looking, SLOW};
use super::workspaces::{self, Parent, looks::is_slow};
use crate::agents::commands::Place as At;
use crate::config::OwnModels;
use crate::instance;

const SHELL: &str = "shell";
pub const AGENTS: [Agent; 2] = [Agent::Claude, Agent::Codex];

const NO_FOLDER: &str = "this folder is not offered any more: choose another one";
const NO_PROGRAM: &str = "NyX does not start this program: choose one that it offers";
const NO_MODEL: &str = "NyX does not offer this model for a new session";
const NO_EFFORT: &str = "NyX does not offer this effort for a new session";
const NO_MODE: &str = "NyX does not offer this mode for a new session";
const PLAIN: &str = "a shell takes no model, no effort and no mode";
const NO_PROMPT: &str = "a shell takes no prompt: it would run it";
const NO_COMMAND: &str = "the agent would run what begins with ! in a shell: say it in words, or type it in the conversation";

/// Most folders that are offered, those that are open first.
pub const FOLDERS: usize = nyx_remote::limits::MAX_FOLDERS;

/// What the windows know of it at this moment.
#[derive(Clone, Debug, Default)]
pub struct Open {
    /// The folders of the panes that a phone may see, tab for tab.
    pub folders: Vec<PathBuf>,
    pub models: Models,
    /// The panes of agents that do not say their model: their transcripts may.
    pub unsaid: Vec<(u64, Agent)>,
    /// The models that the person wrote into the config file.
    pub own: OwnModels,
    /// Where the files of Codex are.
    pub codex_home: Option<PathBuf>,
    /// What those files name, once they were read.
    pub codex: Vec<Named>,
    /// The folders with projects.
    pub parents: Vec<Parent>,
    /// The folder of the person: a phone names none outside it.
    pub home: PathBuf,
    /// Where phones began a session, without links, and when, in seconds since 1970.
    pub used: Vec<(PathBuf, u64)>,
}

/// A folder in which a session can begin.
struct Place {
    /// Made of `real`: a pane that is opened there says where it is without links, and the
    /// folder has to keep its id.
    id: String,
    /// As it is called where it was found, to be shown.
    path: PathBuf,
    /// Where it is, without links: a session begins there.
    real: PathBuf,
    open: bool,
}

/// All of them, and what came of the folders with projects.
pub struct Places {
    all: Vec<Place>,
    pub parents: Vec<WorkspaceParent>,
    /// A folder did not answer in time, so what it has is not among them.
    slow: bool,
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

/// The folders in which a session can begin: those that are open, above each the top of its
/// repository, and then what is in the folders with projects. Each once, however it is
/// spelled. One whose disk does not say in time that it is there is left out.
pub fn places(open: &Open, looking: &Looking) -> Places {
    let (mut all, mut known) = (Vec::new(), HashSet::new());
    let mut take = |path: PathBuf, real: PathBuf, open: bool| {
        if !known.contains(&real) {
            if all.len() >= FOLDERS {
                return false;
            }
            known.insert(real.clone());
            all.push(Place { id: id(&real), path, real, open });
        }
        true
    };
    let (seen, stand) = looking.look(&open.parents, &open.folders, &open.home);
    let slow = seen.iter().any(is_slow) || stand.iter().any(is_slow);
    for place in stand.iter().flatten().flat_map(|stand| stand.iter()) {
        take(place.path.clone(), place.real.clone(), true);
    }
    let parents = open.parents.iter().zip(seen).map(|(parent, seen)| {
        let offered = seen.as_ref().map_or(0, |found| found.names.iter().take_while(|name| take(parent.path.join(name), found.real.join(name), false)).count());
        workspaces::told(parent, &seen, offered)
    });
    let parents = parents.collect();
    Places { all, parents, slow }
}

/// `path` as a phone shows it: on one line, whatever its name has in it.
pub fn label(path: &Path) -> String {
    crate::app::tilde(path).chars().map(|c| if c.is_control() { '\u{fffd}' } else { c }).collect()
}

pub fn options(open: &Open, looking: &Looking) -> SessionOptions {
    let words = |all: &[&str]| all.iter().map(|word| word.to_string()).collect();
    let agents = AGENTS.map(|agent| SessionProgram { program: agent.program().into(), models: models::offered(agent, open), efforts: words(offer::efforts()), modes: words(&offer::modes(agent)) });
    let used = |path: &Path| open.used.iter().find(|(folder, _)| folder == path).map(|(_, at)| *at);
    let folders = places(open, looking).all.into_iter().map(|place| SessionFolder { label: label(&place.path), open: place.open, used: used(&place.real), id: place.id });
    let shell = SessionProgram { program: SHELL.into(), ..SessionProgram::default() };
    SessionOptions { folders: folders.collect(), programs: [shell].into_iter().chain(agents).collect() }
}

/// What `new` comes to, or why there is no such session. Everything in it has to be among
/// the [`options`] of this moment.
pub fn wanted(new: &NewSession, open: &Open, looking: &Looking) -> Result<Session, String> {
    let places = places(open, looking);
    // It may be in the one that did not answer.
    let none = if places.slow { SLOW } else { NO_FOLDER };
    let folder = places.all.into_iter().find(|place| place.id == new.folder).map(|place| place.real).ok_or(none)?;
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
    if model.is_some_and(|model| !is_offered(agent, model, open)) {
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
    /// Reads what the files of Codex name, and what the agents run with that do not say it.
    /// That can take seconds. The app remembers the latter: it can be chosen also when that
    /// agent is gone.
    fn read_models(&self, open: &mut Open) {
        open.codex = open.codex_home.as_deref().map(super::codex::models).unwrap_or_default();
        let model = |(pane, agent)| Some((agent, self.talks.runs_with(pane)?.model_id?));
        let read: Vec<(Agent, String)> = std::mem::take(&mut open.unsaid).into_iter().filter_map(model).collect();
        if !read.is_empty() {
            open.models.add(read.clone(), super::unix(SystemTime::now()));
            self.tell(Event::Models(read));
        }
    }

    pub(super) fn session_options_now(&self) -> Result<SessionOptions, String> {
        let mut open = self.ask(instance::ANSWER_WAIT, Event::Open)?;
        self.read_models(&mut open);
        Ok(options(&open, &self.looking))
    }

    pub(super) fn start_session(&self, new: &NewSession) -> Result<u64, String> {
        // From here on: who asked gives up after a while, and may ask again.
        let asked = Instant::now();
        let mut open = self.ask(instance::ANSWER_WAIT, Event::Open)?;
        if let (Some(agent), Some(model)) = (agent_of(new), new.model.as_deref())
            && !is_offered(agent, model, &open)
        {
            self.read_models(&mut open);
        }
        let session = wanted(new, &open, &self.looking)?;
        if let Some(first) = &session.first {
            self.is_whole_there(At::new(first.agent, session.start.folder.clone()), &first.text)?;
        }
        let window = new.window;
        self.ask(OPENING.saturating_sub(asked.elapsed()), |reply| Event::NewSession { window, session, asked, reply })?
    }
}

#[cfg(test)]
mod tests;
