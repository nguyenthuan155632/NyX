//! What can be typed after a `/` to the agent in a pane, for a phone that offers it: the
//! commands it has built in (`nyx_agents::commands`), and those that the person, the
//! project and the plugins have in files. Of Codex those are skills, after a `$`. Read when a
//! phone asks, on the thread of that phone, and never more of a file than what it says of
//! itself.

mod codex;
mod files;
mod plugins;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nyx_agents::{Agent, commands as known};
use nyx_remote::limits::MAX_COMMANDS;
use nyx_remote::{AgentCommand, AgentCommands, CommandOpens, CommandSource};

use super::{of_kind, sight};
use crate::pilot::destination::Held;
use files::Walk;

/// How long what was read is good for. Several phones ask at once, and each command that
/// is sent is looked up as well.
const FRESH: Duration = Duration::from_secs(5);
/// Most folders above the one an agent works in that are looked at.
const ABOVE: usize = 40;
/// Longest text after a command that goes into the prompt with it.
const TOGETHER: usize = 200;

/// Which agent it is, and where its files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub agent: Agent,
    pub cwd: Option<PathBuf>,
    /// The folder of the agent itself, such as `~/.claude`.
    pub config: Option<PathBuf>,
    /// That of the person, where Codex has skills as well.
    pub home: Option<PathBuf>,
}

impl Place {
    /// Of an agent that is to start in `cwd`.
    pub fn new(agent: Agent, cwd: PathBuf) -> Self {
        Self::of(agent, Some(cwd), None)
    }

    fn of(agent: Agent, cwd: Option<PathBuf>, config: Option<PathBuf>) -> Self {
        let home = dirs::home_dir().filter(|_| agent == Agent::Codex);
        Self { agent, cwd, config: config.or_else(|| sight::config(agent)), home }
    }
}

/// What the thread of the windows knows of the agent in a pane. The rest is seen apart
/// from it.
pub struct At {
    pub held: Held,
    /// Where it was last known to work.
    pub cwd: Option<PathBuf>,
    pub transcript: Option<(Agent, PathBuf)>,
    /// It asks something: then a text is the answer to that.
    pub asks: bool,
}

impl At {
    /// `None` when no agent has the terminal.
    pub fn place(self) -> Option<Place> {
        let agent = of_kind(self.held.job()?.kind);
        let config = self.transcript.filter(|(of, _)| *of == agent).and_then(|(_, path)| config_of(agent, &path));
        Some(Place::of(agent, self.held.cwd().or(self.cwd), config))
    }
}

/// The commands of one agent.
#[derive(Debug)]
pub struct Commands {
    agent: Agent,
    all: Vec<AgentCommand>,
    /// All names there are, without the `/`: also of what is not offered.
    names: Vec<String>,
    /// The same of the skills of Codex, without the `$`.
    skills: Vec<String>,
}

impl Commands {
    pub fn read(place: &Place) -> Self {
        let (mut all, mut names, skills) = match place.agent {
            Agent::Claude => {
                let mut walk = Walk::new('/');
                of_claude(&mut walk, place);
                let (all, names) = walk.done();
                (all, names, Vec::new())
            }
            // It has no commands in files.
            Agent::Codex => {
                let mut walk = Walk::new('$');
                codex::read(&mut walk, place);
                let (all, skills) = walk.done();
                (all, Vec::new(), skills)
            }
        };
        let builtin = known::builtin(place.agent);
        all.truncate(MAX_COMMANDS.saturating_sub(builtin.len()));
        all.sort_by(|a, b| a.name.cmp(&b.name));
        for command in builtin {
            // A command of the person comes before one that is built in.
            if !names.iter().any(|name| name == command.name) {
                all.push(told(command));
            }
            names.extend(command.aliases.iter().chain([&command.name]).map(|name| name.to_string()));
        }
        Self { agent: place.agent, all, names, skills }
    }

    pub fn told(&self) -> AgentCommands {
        AgentCommands { commands: self.all.clone() }
    }

    /// Why `text` is not to be sent, when it is a part of the name of a command: the
    /// agent would run one that it begins, and which is only seen at the Mac. After a `/`
    /// alone it would run the first of all. A part of the name of a skill calls none.
    pub fn refuses(&self, text: &str) -> Option<String> {
        if self.agent == Agent::Codex && text.trim_start().starts_with('$') {
            return self.refuses_skill(text.trim());
        }
        if text.trim() == "/" {
            return Some("there is no command in /: send its whole name".into());
        }
        let (name, _) = known::called(text).filter(|(_, args)| args.trim_end().is_empty())?;
        let other = known::mistaken(name, self.names.iter().map(String::as_str))?;
        Some(format!("there is no command /{name}, and the agent would run another for it, such as /{other}: send the whole name"))
    }

    fn refuses_skill(&self, text: &str) -> Option<String> {
        if text == "$" {
            return Some("there is no skill in $: send its whole name".into());
        }
        let other = known::part_of_skill(text, self.skills.iter().map(String::as_str))?;
        Some(format!("there is no skill {text}, but one such as ${other}: send the whole name"))
    }
}

fn told(command: &known::Builtin) -> AgentCommand {
    AgentCommand {
        name: format!("/{}", command.name),
        aliases: command.aliases.iter().map(|name| format!("/{name}")).collect(),
        about: Some(command.about.into()),
        args: command.args.map(Into::into),
        source: CommandSource::Builtin,
        opens: command.menu.then_some(CommandOpens::Menu),
    }
}

fn of_claude(walk: &mut Walk, place: &Place) {
    let config = place.config.as_deref();
    let (top, dirs) = place.cwd.as_deref().map(project).unwrap_or_default();
    // A home folder can be one that is worked in.
    let same = |dir: &Path| config.is_some_and(|config| dir.canonicalize().ok() == config.canonicalize().ok());
    let own: Vec<PathBuf> = dirs.iter().map(|dir| dir.join(".claude")).filter(|dir| dir.is_dir() && !same(dir)).collect();
    if let Some(config) = config {
        walk.skills(&config.join("skills"), None, "", CommandSource::Skill);
    }
    for dir in &own {
        walk.skills(&dir.join("skills"), Some(&top), "", CommandSource::Skill);
    }
    for dir in &own {
        walk.commands(&dir.join("commands"), Some(&top), "", CommandSource::Project);
    }
    if let Some(config) = config {
        walk.commands(&config.join("commands"), None, "", CommandSource::User);
        plugins::read(walk, config, &own, place.cwd.as_deref());
    }
}

/// The top of the repository that `cwd` is in, and the folders from `cwd` up to it.
/// Without one that is `cwd` alone.
fn project(cwd: &Path) -> (PathBuf, Vec<PathBuf>) {
    let above: Vec<PathBuf> = cwd.ancestors().take(ABOVE).map(PathBuf::from).collect();
    let end = above.iter().position(|dir| dir.join(".git").exists()).unwrap_or(0);
    (above.get(end).cloned().unwrap_or_default(), above.into_iter().take(end + 1).collect())
}

/// The folder of the agent whose transcript this is. `None` when it is not where the
/// agent has them.
pub fn config_of(agent: Agent, transcript: &Path) -> Option<PathBuf> {
    let all = match agent {
        Agent::Claude => transcript.parent()?.parent().filter(|dir| dir.ends_with("projects")),
        // In folders for the year, the month and the day.
        Agent::Codex => transcript.ancestors().skip(1).find(|dir| dir.ends_with("sessions")),
    };
    all?.parent().map(PathBuf::from)
}

/// What was read last.
#[derive(Default)]
pub struct Cache(Mutex<Option<(Place, Instant, Arc<Commands>)>>);

impl Cache {
    pub fn of(&self, place: Place) -> Arc<Commands> {
        let last = self.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some((_, _, commands)) = last.filter(|(of, at, _)| *of == place && at.elapsed() < FRESH) {
            return commands;
        }
        let commands = Arc::new(Commands::read(&place));
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((place, Instant::now(), commands.clone()));
        commands
    }
}

/// `text` as it is pasted for an agent, and what is pasted after that was read. Claude
/// Code takes a long paste for a text that came from elsewhere, and runs no command that
/// is in one: so the name goes before the rest. Codex finds its skills wherever they are,
/// but while its menu of them is open, Return takes what is lit there and sends nothing: a
/// space closes that.
pub fn in_parts(agent: Agent, text: &str) -> (String, Option<String>) {
    let closed = |text: &str| if agent == Agent::Codex && known::ends_in_skill(text) { format!("{text} ") } else { text.into() };
    match known::called(text) {
        Some((name, args)) if args.len() > TOGETHER || args.trim_end().contains(['\n', '\r']) => (format!("/{name} "), Some(closed(args))),
        // It is a command only at the very start.
        Some(_) => (closed(text.trim_start()), None),
        None => (closed(text), None),
    }
}

#[cfg(test)]
mod tests;
