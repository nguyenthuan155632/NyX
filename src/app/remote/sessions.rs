//! A phone wants a new session: what there is to choose from, the tab with what it chose,
//! and the first prompt once the agent reads it (see `crate::remote::sessions` and
//! `crate::remote::first`).

use std::sync::mpsc::{self, Receiver, TryRecvError};

use nyx_vt::TermMode;

use super::*;
use crate::agents::of_kind;
use crate::remote::first::{Front, LOOKS, Look, Next, Waits};
use crate::remote::host::{OPENING, too_late};
use crate::remote::sessions::{First, Open, Session, dropped};
use crate::remote::unix;
use crate::remote::workspaces::merged;

/// A first prompt that waits for its agent.
pub(super) struct Prompt {
    pane: u64,
    first: First,
    /// When the command of the agent was typed, which is not yet.
    since: Option<Instant>,
    waits: Waits,
    /// It is on its way: what comes of it.
    sent: Option<Receiver<Result<(), String>>>,
}

impl App {
    /// What a session can be made of. Of a pane that is kept on the Mac a phone does not
    /// learn that a folder is open there.
    pub(super) fn open_for_sessions(&self) -> Open {
        let told = |id: &u64| !self.agents.is_kept(*id);
        let (mut models, mut unsaid) = (self.remote.choices.models().clone(), Vec::new());
        let now = unix(SystemTime::now());
        // In one order each time: they are the newest last, and nobody said anything now.
        let mut panes: Vec<u64> = self.agents.panes().filter(told).collect();
        panes.sort_unstable();
        for id in panes {
            match (self.agents.of(id).map(|known| known.state.agent), self.agent_runs_with(id).and_then(|info| info.model_id)) {
                (Some(agent), Some(model)) => drop(models.add([(agent, model)], now)),
                (Some(agent), None) => unsaid.push((id, agent)),
                (None, _) => {}
            }
        }
        let session = |id: u64| Some(self.agents.of(id)?.state.session.as_ref()?.session_id.clone());
        Open {
            folders: self.folders_of(|id| told(&id)),
            models,
            unsaid,
            own: self.config.remote.models.clone(),
            codex_home: crate::remote::codex::home(),
            kept: self.agents.panes().filter(|id| !told(id)).filter_map(session).collect(),
            codex: Vec::new(),
            parents: merged(&self.config.remote.workspaces, self.remote.choices.parents()),
            home: dirs::home_dir().unwrap_or_default(),
            used: self.remote.choices.used().to_vec(),
        }
    }

    /// Opens the tab, and says which pane it has.
    pub(super) fn session_for_phone(&mut self, window: u64, session: Session, asked: Instant) -> Result<u64, String> {
        if too_late(asked, OPENING, Instant::now()) {
            return Err(instance::BUSY.into());
        }
        let wid = self.window_numbered(window)?;
        let folder = session.start.folder.clone();
        let pane = self.tab_with(wid, session.start)?;
        self.session_began(folder);
        self.remote.first.extend(session.first.map(|first| Prompt { pane, first, since: None, waits: Waits::default(), sent: None }));
        Ok(pane)
    }

    /// The command of the agent in pane `id` was not typed, so nobody is there for what it
    /// was to be told.
    pub(super) fn forget_first(&mut self, id: u64) {
        self.remote.first.retain(|prompt| prompt.pane != id);
    }

    /// The remote is off: nothing that a phone began goes on, and the person is told so.
    pub(super) fn forget_sessions(&mut self) {
        let starting: Vec<u64> = std::mem::take(&mut self.remote.starting).iter().map(|starting| starting.pane).collect();
        let waits = |prompt: &Prompt| !starting.contains(&prompt.pane) && !prompt.sent.as_ref().is_some_and(|sent| sent.try_recv() == Ok(Ok(())));
        let waiting = std::mem::take(&mut self.remote.first).iter().filter(|prompt| waits(prompt)).count();
        if let Some(what) = dropped(starting.len(), waiting) {
            self.say(what);
        }
    }

    /// Hands a first prompt to its agent when that reads it. When to look again.
    pub(super) fn first_due(&mut self, now: Instant) -> Option<Instant> {
        for mut prompt in std::mem::take(&mut self.remote.first) {
            match self.prompt_goes_on(&mut prompt, now) {
                Ok(true) => self.remote.first.push(prompt),
                Ok(false) => {}
                Err(why) => self.say(format!("The first prompt was not sent: {why}")),
            }
        }
        (!self.remote.first.is_empty()).then(|| now + LOOKS)
    }

    /// The next step of `prompt`: whether there is one after it, or why it ends here.
    fn prompt_goes_on(&mut self, prompt: &mut Prompt, now: Instant) -> Result<bool, String> {
        let id = prompt.pane;
        if let Some(sent) = &prompt.sent {
            return match sent.try_recv() {
                Ok(done) => done.map(|()| false),
                Err(TryRecvError::Empty) => Ok(true),
                Err(TryRecvError::Disconnected) => Ok(false),
            };
        }
        if self.is_starting(id) {
            return Ok(true);
        }
        let first = prompt.since.is_none();
        let since = *prompt.since.get_or_insert(now);
        let pane = self.panes.get(&id).filter(|pane| !pane.ended).ok_or("its pane is closed")?;
        if first {
            // The shell had what was typed before.
            pane.kept.typed.borrow_mut().forget();
        }
        // Kept since then: what a phone says does not get there.
        let takes = self.agents.takes(id).map(|ask| ask.is_none());
        if self.agents.is_kept(id) {
            return Err(crate::agents::KEPT.into());
        }
        let to = self.agent_to_answer(id).ok().flatten().filter(|to| of_kind(to.job.kind) == prompt.first.agent);
        let front = match to {
            Some(to) => Front::Agent(to.job),
            None if pane.pty.shell_in_foreground() => Front::Shell,
            None => Front::Other,
        };
        let known = self.agents.of(id).filter(|known| known.is_told() && known.state.agent == prompt.first.agent && known.state.session.is_some());
        let does = known.map(|known| known.state.status.clone());
        let reads = pane.mode().contains(TermMode::BRACKETED_PASTE) && takes == Ok(true) && !self.is_on_its_way(id);
        let next = prompt.waits.next(&Look { front, does, reads }, &mut pane.kept.typed.borrow_mut(), now.saturating_duration_since(since));
        match (next, to) {
            (Next::GiveUp(why), _) => Err(why.into()),
            (Next::Type, Some(to)) => {
                let (reply, sent) = mpsc::sync_channel(1);
                // Only to that one: where it has ended since, a shell would run it.
                self.type_for_agent(to, &prompt.first.text, now, reply);
                prompt.sent = Some(sent);
                Ok(true)
            }
            _ => Ok(true),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::teardown_tests::Held;
    use crate::remote::typed::Put;

    /// What NyX writes there by itself is not of a person.
    #[test]
    fn a_pane_knows_that_a_person_typed_there() {
        let mut held = Held::new();
        let id = held.terminal();
        let pane = &held.panes[&id];
        pane.write(&b"\x0c"[..]);
        assert_eq!(pane.kept.typed.borrow().most(), Put::Nothing);
        pane.type_in(&b"y"[..]);
        assert_eq!(pane.kept.typed.borrow().most(), Put::Answer);
        pane.type_in(&b"\x1b[A"[..]);
        pane.type_in(&b" do it"[..]);
        assert_eq!(pane.kept.typed.borrow().most(), Put::Text);
    }
}
