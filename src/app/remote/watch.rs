//! Finds out what runs in the panes, while a phone is connected and no longer:
//! every `front::EVERY`, and soon after a command started or ended. The app
//! itself looks only at the pane that has the focus.

use std::path::PathBuf;

use super::*;
use crate::pilot::destination::Held;
use crate::agents::millis;
use crate::remote::front::{EVERY, Fronts, Look, SOON, look};

#[derive(Default)]
pub(super) struct Watch {
    pub(super) fronts: Fronts,
    /// When the panes are looked at next; `None` while no phone is connected.
    next: Option<Instant>,
    /// A look is under way.
    looking: bool,
    /// The folder of each pane that git was asked about for a phone.
    asked: HashMap<u64, PathBuf>,
}

impl App {
    pub(super) fn phones_came_or_went(&mut self) {
        let here = self.a_phone_is_here();
        // It may have left because the way is gone.
        let soon = Instant::now() + super::LEFT;
        self.remote.again = self.remote.again.map(|at| if here { at } else { at.min(soon) });
        let watch = &mut self.remote.watch;
        match (here, watch.next) {
            (true, None) => watch.next = Some(Instant::now()),
            // What is seen by a look under way is not kept.
            (false, Some(_)) => *watch = Watch { looking: watch.looking, ..Watch::default() },
            _ => {}
        }
    }

    /// A command started in pane `id`, or ended there.
    pub(in crate::app) fn remote_command(&mut self, id: u64, starts: bool) {
        self.agent_command(id, starts);
        let watch = &mut self.remote.watch;
        if starts {
            watch.fronts.starts(id);
        }
        if let Some(next) = &mut watch.next {
            *next = (*next).min(Instant::now() + SOON);
        }
        self.remote_changed();
    }

    /// A phone is connected.
    pub(super) fn is_watched(&self) -> bool {
        self.remote.watch.next.is_some()
    }

    pub(super) fn watch_due(&mut self, now: Instant) -> Option<Instant> {
        let at = self.remote.watch.next?;
        if at > now {
            return Some(at);
        }
        self.look_at_fronts();
        self.ask_git_for_phones();
        self.remote.watch.next = Some(now + EVERY);
        self.remote.watch.next
    }

    fn look_at_fronts(&mut self) {
        // The last one takes its time: the next round is soon enough.
        if self.remote.watch.looking {
            return;
        }
        let panes = self.panes.values().filter(|pane| !pane.ended && pane.web.is_none());
        let panes: Vec<(u64, Held)> = panes.filter_map(|pane| Some((pane.id, Held::of(&pane.pty)?))).collect();
        let proxy = self.proxy.clone();
        let work = move || {
            let _ = proxy.send_event(UserEvent::Remote(Event::Looked(look(panes))));
        };
        self.remote.watch.looking = std::thread::Builder::new().name("nyx-remote-look".into()).spawn(work).is_ok();
    }

    pub(super) fn fronts_seen(&mut self, looks: Vec<Look>) {
        self.remote.watch.looking = false;
        if self.remote.watch.next.is_none() {
            return;
        }
        let now = millis();
        let mut agents = self.agents.sweep(now);
        let mut fronts = Vec::with_capacity(looks.len());
        for look in looks {
            // Somebody else has the terminal by now: what was seen is old.
            let there = self.panes.get(&look.pane).and_then(|pane| Held::of(&pane.pty)) == Some(look.held);
            if let Some(sight) = look.agent.filter(|_| there)
                && self.agents.saw(look.pane, sight, now)
            {
                agents.push(look.pane);
            }
            fronts.push((look.pane, look.held, look.front));
        }
        agents.iter().for_each(|id| self.post_agent(*id));
        if self.remote.watch.fronts.take(fronts, history::now()) || !agents.is_empty() {
            self.remote_changed();
            self.findings_changed();
            self.repos_changed();
        }
    }

    /// The branch of a tab behind the others is known only of the folder it was
    /// in when it was in front: git is asked once about another.
    fn ask_git_for_phones(&mut self) {
        let focused = self.windows.values().flat_map(|win| &win.tabs).map(|tab| tab.focus);
        let stale = focused.filter_map(|id| {
            let pane = self.panes.get(&id).filter(|pane| pane.web.is_none() && !pane.ended)?;
            let cwd = pane.cwd.clone().filter(|cwd| pane.git.cwd.as_ref() != Some(cwd))?;
            (self.remote.watch.asked.get(&id) != Some(&cwd)).then_some((id, cwd))
        });
        for (id, cwd) in stale.collect::<Vec<_>>() {
            self.remote.watch.asked.insert(id, cwd);
            self.request_git(id, git::Ask::Now);
        }
        let panes = &self.panes;
        self.remote.watch.asked.retain(|id, _| panes.contains_key(id));
    }
}
