//! A phone wants another agent like the one in a pane: a tab in the same window, in
//! the folder where that works, and the command typed into its shell (see
//! `crate::remote::starting`).

use nyx_agents::Info;
use nyx_vt::TermMode;

use super::*;
use crate::agents::of_kind;
use crate::pilot::destination::Held;
use crate::pilot::payload::Payload;
use crate::remote::host::{OPENING, too_late};
use crate::remote::starting::{LOOKS, Next, Start, like, next};

/// A command for the shell of a tab that was just opened.
pub(super) struct Starting {
    pub(super) pane: u64,
    line: String,
    since: Instant,
}

impl App {
    /// Opens the tab, and says which pane it has. `read`: what the transcript of the agent
    /// in pane `id` says it runs with.
    pub(super) fn agent_like(&mut self, id: u64, read: Option<Info>, asked: Instant) -> Result<u64, String> {
        if too_late(asked, OPENING, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        let pane = self.panes.get(&id).ok_or("this pane is closed")?;
        let (wid, held) = (pane.window, Held::of(&pane.pty).filter(|_| pane.web.is_none() && !pane.ended));
        let known = self.agents.of(id).filter(|known| held.is_some() && known.runs());
        // One that nothing is known of yet is told by what runs there.
        let agent = known.map(|known| known.state.agent).or_else(|| Some(of_kind(held?.job()?.kind)));
        let info = known.and_then(|_| self.agent_runs_with(id)).unwrap_or_default().over(read.filter(|_| known.is_some()).unwrap_or_default());
        let folder = held.and_then(Held::cwd).or_else(|| pane.cwd.clone());
        let start = like(self.agents.is_kept(id), agent, &info, folder)?;

        self.tab_with(wid, start)
    }

    /// Opens a tab in window `wid` for `start`, whose line is typed once the shell there
    /// reads it. The pane of it.
    pub(super) fn tab_with(&mut self, wid: WindowId, start: Start) -> Result<u64, String> {
        let before = self.focused_pane(wid);
        self.add_tab(wid, Some(start.folder)).map_err(|error| format!("no tab could be opened: {error}"))?;
        let new = self.focused_pane(wid).filter(|new| Some(*new) != before).ok_or("no tab could be opened")?;
        self.redraw(wid);
        if self.panes.get(&new).is_none_or(|pane| pane.ended) {
            return Err("no shell could be started in the new tab".into());
        }
        if !start.line.is_empty() {
            self.remote.starting.push(Starting { pane: new, line: start.line, since: Instant::now() });
        }
        self.remote_changed();
        Ok(new)
    }

    /// Whether a command is about to be typed in pane `id`.
    pub(super) fn is_starting(&self, id: u64) -> bool {
        self.remote.starting.iter().any(|starting| starting.pane == id)
    }

    /// Types what a shell can read by now. When to look again.
    pub(super) fn starting_due(&mut self, now: Instant) -> Option<Instant> {
        for starting in std::mem::take(&mut self.remote.starting) {
            let Some(pane) = self.panes.get(&starting.pane).filter(|pane| !pane.ended) else { continue };
            let edits = pane.mode().contains(TermMode::BRACKETED_PASTE);
            match next(pane.pty.shell_in_foreground(), edits, now.saturating_duration_since(starting.since)) {
                Next::Wait => self.remote.starting.push(starting),
                Next::Type => {
                    if let Err(why) = self.type_line(starting.pane, &Payload::plain(&starting.line)) {
                        self.forget_first(starting.pane);
                        self.say(format!("The agent was not started: {why}"));
                    }
                }
                Next::GiveUp => {
                    self.forget_first(starting.pane);
                    self.say("The agent was not started: something else runs in its tab".into());
                }
            }
        }
        (!self.remote.starting.is_empty()).then(|| now + LOOKS)
    }
}
