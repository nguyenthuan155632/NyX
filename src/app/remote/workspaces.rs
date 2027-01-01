//! What is kept for the next session that a phone begins: the folders with projects that it
//! added, the models that agents run with, and where it began one before (see
//! `crate::remote::choices`).

use nyx_agents::Agent;

use super::*;
use crate::remote::choices::{Choices, FILE};
use crate::remote::repos;
use crate::remote::unix;
use crate::remote::workspaces::{CONFIGURED, THERE};

fn now() -> u64 {
    unix(SystemTime::now())
}

impl App {
    /// Reads them, for the NyX that has the phones. Every other one keeps nothing.
    pub(super) fn load_choices(&mut self) {
        if !self.remote.choices.loaded
            && let Some(state) = instance::state_dir()
        {
            self.remote.choices = Choices::load(state.join(FILE), now(), &self.config.remote.workspaces);
        }
    }

    /// Writes them, unless no phone is let in: then nobody is offered any of it.
    fn save_choices(&mut self) {
        if self.has_phones()
            && self.config.remote.on()
            && let Err(why) = self.remote.choices.save()
        {
            eprintln!("nyx: cannot save what phones are offered for a session: {why}");
        }
    }

    /// Remembers what the agent in pane `id` runs with, for when it has ended.
    pub(in crate::app) fn model_seen(&mut self, id: u64) {
        if !self.agents.is_kept(id)
            && let Some(agent) = self.agents.of(id).map(|known| known.state.agent)
            && let Some(model) = self.agent_runs_with(id).and_then(|info| info.model_id)
            && self.remote.choices.saw(agent, &model, now())
        {
            self.save_choices();
        }
    }

    pub(super) fn models_read(&mut self, read: Vec<(Agent, String)>) {
        if self.remote.choices.read(read, now()) {
            self.save_choices();
        }
    }

    pub(super) fn session_began(&mut self, folder: PathBuf) {
        self.remote.choices.began(folder, now());
        self.save_choices();
    }

    /// The list is what a phone is told next, so one that gave up did not change it.
    pub(super) fn add_workspace(&mut self, path: PathBuf, asked: Instant) -> Result<(), String> {
        if instance::too_late(asked, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        if self.config.remote.workspaces.contains(&path) {
            return Err(THERE.into());
        }
        self.remote.choices.add_parent(path)
    }

    pub(super) fn remove_workspace(&mut self, workspace: &str, asked: Instant) -> Result<(), String> {
        if instance::too_late(asked, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        if self.config.remote.workspaces.iter().any(|path| repos::id(path) == workspace) {
            return Err(CONFIGURED.into());
        }
        self.remote.choices.remove_parent(workspace)
    }
}
