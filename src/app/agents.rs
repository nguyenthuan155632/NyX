//! What the agents in the panes do, for the phones: what their hooks say
//! (`nyx agent`), what they write to their terminal and what is seen of them
//! goes into `crate::agents`, and from there to whoever is shown it.

use super::*;
use crate::agents::{millis, talks::Posted, told};
use crate::instance::agent::{Ask, Body, Runs, Told};
use nyx_agents::Info;
use nyx_remote::AgentInfo;

impl App {
    /// What a hook said, or asked. The answer is what `nyx agent` reads.
    pub(super) fn agent_request(&mut self, ask: &Ask) -> instance::Answer {
        let shell = self.panes.get(&ask.pane).filter(|pane| pane.web.is_none()).and_then(|pane| pane.pty.live_shell_pid());
        // Whoever sends it has to run in the pane it names, as for `nyx pilot`.
        let runs = shell.and_then(|shell| ask.from.runs(shell)).ok_or("this was not sent from that pane")?;
        let Runs::Agent(process) = runs else {
            return Ok(Told::Gone.body());
        };
        let (now, at) = (millis(), Instant::now());
        let (told, changed) = match &ask.body {
            Body::Event(event) => self.agents.hear(ask.pane, event, process, self.phones_can_answer(), now, at),
            Body::Result(id) => self.agents.result(ask.pane, id, now, at),
            Body::Limits(windows) => {
                self.remote.usage.heard(ask.pane, ask.agent, windows, self.agents.is_kept(ask.pane));
                return Ok(Told::Gone.body());
            }
            Body::Shown(shown) => (Told::Gone, self.agents.shown(ask.pane, shown, process, now)),
        };
        // Also when nothing of it changed: what it did is in its transcript now.
        if changed || matches!(ask.body, Body::Event(_)) {
            self.agent_changed(ask.pane, changed);
        }
        Ok(told.body())
    }

    /// Something of the agent in pane `id` may be different: `state` when that
    /// is known.
    pub(super) fn agent_changed(&mut self, id: u64, state: bool) {
        self.model_seen(id);
        self.post_agent(id);
        self.pane_worked(id);
        self.council_changed(id);
        if state {
            self.remote_changed();
            self.findings_changed();
            // They say which agent can do something there.
            self.repos_changed();
        }
    }

    /// What the conversation of pane `id` is read from, and what stands with it.
    pub(super) fn agent_posted(&self, id: u64) -> Option<Posted> {
        let known = self.agents.of(id)?;
        let branch = self.panes.get(&id).and_then(|pane| pane.git.branch.as_deref());
        Some(Posted {
            agent: known.state.agent,
            transcript: known.transcript(),
            new: known.is_new(),
            status: told::status(&known.state),
            ask: told::ask(&known.state, branch, palettes::tilde),
            info: self.agent_info(id)?,
            subs: known.state.subs().to_vec(),
            began: known.state.began,
            kept: self.agents.is_kept(id),
        })
    }

    /// What the agent in pane `id` runs with.
    pub(super) fn agent_info(&self, id: u64) -> Option<AgentInfo> {
        let branch = self.panes.get(&id).and_then(|pane| pane.git.branch.as_deref());
        Some(told::info(self.agent_runs_with(id)?, branch, palettes::tilde))
    }

    /// The same as the agent says it, but for what only its transcript has.
    pub(super) fn agent_runs_with(&self, id: u64) -> Option<Info> {
        let state = &self.agents.of(id)?.state;
        // It may have shown its status line before anything was known of it.
        let line = self.panes.get(&id).and_then(|pane| pane.segments.text(state.agent.program())).map(Info::of_status_line).unwrap_or_default();
        Some(state.info.clone().over(line))
    }

    /// Segment `key` of the status bar is set in pane `id`, which does not have it
    /// yet: an agent tells its status line so.
    pub(super) fn agent_shows(&mut self, id: u64, key: &str, text: &str) {
        // The status line of Codex takes its segment away when that has ended.
        if text.is_empty() {
            for ended in self.agents.sweep(millis()) {
                self.agent_changed(ended, true);
            }
        }
        let short = |app: &Self| app.agent_info(id).and_then(told::info_short);
        let had = short(self);
        if self.agents.shows(id, key, text) {
            self.post_agent(id);
            if short(self) != had {
                self.remote_changed();
            }
        }
    }

    /// The program in pane `id` wrote what it does (OSC 7501).
    pub(super) fn agent_wrote(&mut self, id: u64, text: String) {
        if self.agents.wrote(id, text, millis()) {
            self.agent_changed(id, true);
        }
    }

    /// A command started in pane `id`, or ended there.
    pub(super) fn agent_command(&mut self, id: u64, starts: bool) {
        self.agents.command(id, starts, millis());
        self.agent_changed(id, false);
    }

    /// Keeps pane `id` on the Mac, or no longer: what phones see of it now is
    /// taken from them.
    pub(super) fn keep_agent(&mut self, id: u64, keep: bool) {
        self.agents.keep(id, keep);
        self.agent_changed(id, true);
        self.kept_changed(id, keep);
        self.mark_session();
    }

    pub(super) fn agent_closed(&mut self, id: u64) {
        self.agents.close(id);
        self.council_closed(id);
        self.post_agent(id);
        self.repos_changed();
        self.findings_changed();
    }
}
