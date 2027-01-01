//! The models that a phone is offered for a new session: those the person wrote into the
//! config file, those that the agent always takes or that its own files name, and those
//! that agents were seen to run with.

use nyx_agents::{Agent, offer};
use nyx_remote::SessionModel;
use serde::{Deserialize, Serialize};

use super::sessions::Open;

/// Most models of one agent that are remembered, and most that the config file or the
/// files of an agent may add to them.
pub const MODELS: usize = 20;
/// One that no agent ran with for so long, in seconds, is not remembered at the next start.
const FORGOTTEN: u64 = 90 * 24 * 60 * 60;
/// How old the time in the file may be before it is written again, in seconds: agents say
/// their model with everything that they do.
const STALE: u64 = 10 * 60;
/// The same for what is only read in a transcript, each time that a phone asks what there is:
/// it is written so that it is not [`FORGOTTEN`].
const STALE_READ: u64 = 24 * 60 * 60;

/// The models that agents ran with, the newest first. Kept over a restart (see `choices`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Models(Vec<Ran>);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Ran {
    agent: Agent,
    id: String,
    /// When, in seconds since 1970.
    at: u64,
    /// What of that is in the file.
    written: u64,
}

/// One as it is written into the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stored {
    program: String,
    id: String,
    at: u64,
}

impl Models {
    /// `agent` runs with the model `id`. Whether the file is to have that.
    pub fn saw(&mut self, agent: Agent, id: &str, now: u64) -> bool {
        let known = self.0.iter().position(|ran| ran.agent == agent && ran.id == id).map(|at| self.0.remove(at));
        let written = known.map_or(0, |ran| ran.written);
        self.0.insert(0, Ran { agent, id: id.into(), at: now, written });
        let mut left = MODELS;
        self.0.retain(|ran| ran.agent != agent || left.checked_sub(1).inspect(|less| left = *less).is_some());
        now.abs_diff(written) >= STALE
    }

    /// Those of `read` that are not known come after those that are: nothing says when an
    /// agent ran with them last. One that is known keeps its place, and is not forgotten.
    /// Whether the file is to have that.
    pub fn add(&mut self, read: impl IntoIterator<Item = (Agent, String)>, now: u64) -> bool {
        let mut save = false;
        for (agent, id) in read {
            if let Some(ran) = self.0.iter_mut().find(|ran| ran.agent == agent && ran.id == id) {
                ran.at = now;
                save |= now.abs_diff(ran.written) >= STALE_READ;
            } else if self.of(agent).count() < MODELS {
                self.0.push(Ran { agent, id, at: now, written: 0 });
                save = true;
            }
        }
        save
    }

    pub fn of(&self, agent: Agent) -> impl Iterator<Item = &str> {
        self.0.iter().filter(move |ran| ran.agent == agent).map(|ran| ran.id.as_str())
    }

    /// For the file, which has them from now on.
    pub fn stored(&mut self) -> Vec<Stored> {
        self.0.iter_mut().map(|ran| {
            ran.written = ran.at;
            Stored { program: ran.agent.program().into(), id: ran.id.clone(), at: ran.at }
        }).collect()
    }

    /// What the file had, as far as it can be used.
    pub fn read(stored: Vec<Stored>, now: u64) -> Self {
        let mut models = Self::default();
        for Stored { program, id, at } in stored {
            let agent = super::sessions::AGENTS.into_iter().find(|agent| agent.program() == program);
            if let Some(agent) = agent.filter(|_| offer::is_model(&id) && now.saturating_sub(at) < FORGOTTEN)
                && models.of(agent).count() < MODELS
                && !models.of(agent).any(|known| known == id)
            {
                models.0.push(Ran { agent, id, at, written: at });
            }
        }
        models
    }
}

/// A model that the files of an agent name, with what they call it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub name: Option<String>,
}

/// What can be chosen for `agent`, each once.
pub fn offered(agent: Agent, open: &Open) -> Vec<SessionModel> {
    let (own, files) = match agent {
        Agent::Claude => (&open.own.claude, &[][..]),
        Agent::Codex => (&open.own.codex, &open.codex[..]),
    };
    let ids = own.iter().map(String::as_str).chain(offer::models(agent)).chain(files.iter().map(|model| model.id.as_str())).chain(open.models.of(agent));
    let mut models: Vec<SessionModel> = Vec::new();
    for id in ids {
        if models.iter().all(|known| known.id != id) {
            let name = files.iter().find(|model| model.id == id).and_then(|model| model.name.clone());
            models.push(SessionModel { id: id.into(), name: name.unwrap_or_else(|| offer::model_name(id)) });
        }
    }
    models
}

pub fn is_offered(agent: Agent, id: &str, open: &Open) -> bool {
    offered(agent, open).iter().any(|model| model.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60;
    const NOW: u64 = 1_800_000_000;

    fn of(models: &Models, agent: Agent) -> Vec<&str> {
        models.of(agent).collect()
    }

    #[test]
    fn the_newest_are_remembered_first_and_not_too_many() {
        let mut models = Models::default();
        for id in ["a", "b", "b", "a"] {
            models.saw(Agent::Claude, id, NOW);
        }
        models.saw(Agent::Codex, "a", NOW);
        assert_eq!(of(&models, Agent::Claude), ["a", "b"]);
        for n in 0..MODELS + 5 {
            models.saw(Agent::Claude, &n.to_string(), NOW);
        }
        assert_eq!((models.of(Agent::Claude).count(), models.of(Agent::Claude).next(), models.of(Agent::Codex).count()), (MODELS, Some("24"), 1));
    }

    /// What is only found in a transcript was not seen just now.
    #[test]
    fn those_that_were_read_come_after_those_that_were_seen() {
        let mut models = Models::default();
        for id in ["old", "new"] {
            models.saw(Agent::Claude, id, NOW);
        }
        assert!(models.add(["read", "old", "new", "read"].map(|id| (Agent::Claude, id.to_string())), NOW));
        models.stored();
        assert!(!models.add([(Agent::Claude, "read".to_string())], NOW), "nothing is new of it");
        assert_eq!(of(&models, Agent::Claude), ["new", "old", "read"]);
        models.add((0..MODELS).map(|n| (Agent::Claude, n.to_string())), NOW);
        assert_eq!((models.of(Agent::Claude).count(), models.of(Agent::Claude).next()), (MODELS, Some("new")));
    }

    /// Two agents that work side by side say so many times a second.
    #[test]
    fn the_file_is_not_written_with_everything_an_agent_does() {
        let mut models = Models::default();
        assert!(models.saw(Agent::Claude, "a", NOW));
        assert!(models.saw(Agent::Claude, "b", NOW));
        models.stored();
        for n in 0..STALE {
            assert!(!models.saw(Agent::Claude, if n % 2 == 0 { "a" } else { "b" }, NOW + n));
        }
        assert!(models.saw(Agent::Claude, "a", NOW + STALE));
    }

    /// Of an agent without hooks nothing else says what it runs with.
    #[test]
    fn what_is_read_again_and_again_is_not_forgotten() {
        let mut models = Models::default();
        for id in ["old", "new"] {
            models.saw(Agent::Claude, id, NOW);
        }
        let mut file = models.stored();
        for hour in 1..=100 * 24 {
            let now = NOW + hour * 60 * 60;
            let save = models.add([(Agent::Claude, "old".to_string())], now);
            assert_eq!(save, hour % 24 == 0, "once a day");
            if save {
                file = models.stored();
            }
        }
        assert_eq!(of(&models, Agent::Claude), ["new", "old"]);
        assert_eq!(of(&Models::read(file, NOW + 100 * DAY), Agent::Claude), ["old"]);
    }

    #[test]
    fn what_the_file_has_is_looked_at_before_it_is_used() {
        let mut models = Models::default();
        models.saw(Agent::Codex, "gpt-6.2-sol", NOW - 91 * DAY);
        models.saw(Agent::Claude, "claude-opus-5-6", NOW - 89 * DAY);
        models.saw(Agent::Claude, "claude-sonnet-5-6", NOW);
        let mut stored = models.stored();
        for (program, id) in [("bash", "x"), ("claude", "--resume"), ("claude", "a b"), ("claude", "claude-sonnet-5-6")] {
            stored.push(Stored { program: program.into(), id: id.into(), at: NOW });
        }
        let mut read = Models::read(stored, NOW);
        assert_eq!((of(&read, Agent::Claude), of(&read, Agent::Codex).len()), (vec!["claude-sonnet-5-6", "claude-opus-5-6"], 0));
        assert!(!read.saw(Agent::Claude, "claude-sonnet-5-6", NOW + 1), "the file has it");
    }

    #[test]
    fn those_of_the_person_come_first_and_each_is_offered_once() {
        let mut open = Open::default();
        open.own.claude = vec!["claude-opus-5-6".into(), "sonnet".into()];
        open.own.codex = vec!["gpt-own".into(), "gpt-6.2-sol".into()];
        let named = |id: &str, name: Option<&str>| Named { id: id.into(), name: name.map(Into::into) };
        open.codex = vec![named("gpt-6.3-astra", Some("GPT-6.3 Astra")), named("gpt-6.2-sol", Some("GPT-6.2 Sol")), named("gpt-plain", None)];
        open.models.saw(Agent::Claude, "claude-opus-5-6", NOW);
        open.models.saw(Agent::Claude, "claude-haiku-5-5", NOW);
        open.models.saw(Agent::Codex, "gpt-seen", NOW);
        let ids = |agent| offered(agent, &open).into_iter().map(|model| model.id).collect::<Vec<_>>();
        assert_eq!(ids(Agent::Claude), ["claude-opus-5-6", "sonnet", "opus", "haiku", "fable", "opusplan", "claude-haiku-5-5"]);
        assert_eq!(ids(Agent::Codex), ["gpt-own", "gpt-6.2-sol", "gpt-6.3-astra", "gpt-plain", "gpt-seen"]);
        let names: Vec<_> = offered(Agent::Codex, &open).into_iter().map(|model| model.name).collect();
        assert_eq!(names, ["gpt-own", "GPT-6.2 Sol", "GPT-6.3 Astra", "gpt-plain", "gpt-seen"]);
        assert!(is_offered(Agent::Claude, "fable", &open) && !is_offered(Agent::Codex, "fable", &open));
    }
}
