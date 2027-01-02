//! What a Council asks of the panes.

use std::path::PathBuf;

use nyx_agents::{Agent, Status};
use nyx_council::AgentKind;

use super::super::*;
use crate::council::{Does, Sits, World};
use crate::pilot::destination::Held;
use crate::pilot::kinds;

pub(super) struct Panes<'a>(pub(super) &'a App);

fn does(status: &Status) -> Does {
    match status {
        Status::Idle | Status::Finished => Does::Rests,
        Status::Working { .. } => Does::Works,
        Status::Waiting => Does::Asks,
        Status::Stopped => Does::Ended,
    }
}

impl World for Panes<'_> {
    fn shell(&self, pane: u64) -> Option<u32> {
        self.0.panes.get(&pane).filter(|pane| pane.web.is_none())?.pty.live_shell_pid()
    }

    fn sits(&self, id: u64) -> Option<Sits> {
        let pane = self.0.panes.get(&id).filter(|pane| pane.web.is_none() && !pane.ended)?;
        let folder = || pane.pty.shell_cwd().or_else(|| pane.git.cwd.clone());
        if let Some(known) = self.0.agents.of(id).filter(|known| known.runs()) {
            let (state, info) = (&known.state, &known.state.info);
            return Some(Sits {
                agent: match state.agent {
                    Agent::Claude => AgentKind::Claude,
                    Agent::Codex => AgentKind::Codex,
                },
                process: known.process(),
                session: state.session.as_ref().map(|session| session.session_id.clone()),
                model: info.model_id.clone().or_else(|| info.model.clone()),
                folder: info.cwd.clone().or_else(folder),
                does: does(&state.status),
                shown: known.shown_at(),
                began: state.began,
            });
        }
        // Without its hooks it says nothing of itself, and is only seen.
        let job = Held::of(&pane.pty)?.job()?;
        let agent = match job.kind {
            kinds::AgentKind::Claude => AgentKind::Claude,
            kinds::AgentKind::Codex => AgentKind::Codex,
        };
        let process = Some(job.process());
        Some(Sits { agent, process, session: None, model: None, folder: folder(), does: Does::Rests, shown: None, began: None })
    }

    fn panes(&self) -> Vec<u64> {
        let mut windows: Vec<&Win> = self.0.windows.values().collect();
        windows.sort_by_key(|win| std::cmp::Reverse(win.recency()));
        windows.into_iter().flat_map(|win| &win.tabs).flat_map(|tab| tab.tree.ids()).collect()
    }

    fn title(&self, pane: u64) -> String {
        let mut tabs = self.0.windows.values().flat_map(|win| &win.tabs);
        tabs.find(|tab| tab.tree.contains(pane)).map(|tab| self.0.tab_title(tab)).unwrap_or_default()
    }

    fn folder(&self, pane: u64) -> Option<PathBuf> {
        self.0.pane_cwd(pane)
    }

    fn typed(&self, pane: u64) -> Option<Instant> {
        self.0.panes.get(&pane)?.kept.typed_at.get()
    }

    fn used_up(&self, agent: AgentKind) -> bool {
        self.0.remote.usage.is_used_up(match agent {
            AgentKind::Claude => Agent::Claude,
            AgentKind::Codex => Agent::Codex,
        })
    }
}
