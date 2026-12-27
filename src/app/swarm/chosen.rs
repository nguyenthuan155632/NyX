//! What the person does with the list of workers: opens it, goes through it, and
//! has something done to a run or to one task. Only they do: nothing here is a
//! command of `nyx web`.

use super::*;
use crate::sidebar_menu::Mods;
use crate::swarm::RunView;
use crate::swarmlist::{self, Deed, List, Lit, Press};

impl App {
    /// Opens the list of window `wid`, which has the keys then, or closes it.
    pub(in crate::app) fn toggle_workers(&mut self, wid: WindowId) {
        if self.windows.get(&wid).is_some_and(|w| w.workers.open) {
            return self.close_workers(wid);
        }
        // One thing over the panes at a time.
        self.close_finder(wid);
        self.close_history(wid);
        self.close_phone(wid);
        self.drop_menus(wid);
        let focus = self.focused_pane(wid);
        self.end_composition(wid, focus);
        self.with_list(wid, |list, runs| list.open(runs));
        if let Some(win) = self.windows.get_mut(&wid) {
            win.glass_open = false;
        }
        self.showing.page_changed(None);
        self.redraw(wid);
    }

    pub(in crate::app) fn close_workers(&mut self, wid: WindowId) {
        if let Some(win) = self.windows.get_mut(&wid).filter(|w| w.workers.open) {
            win.workers.close();
            win.window.request_redraw();
            // The runs that only it still showed are let go.
            self.showing.page_changed(None);
        }
    }

    /// `act` on the list of window `wid`, with the runs it shows.
    fn with_list<T>(&mut self, wid: WindowId, act: impl FnOnce(&mut List, &[&RunView]) -> T) -> Option<T> {
        let mut list = std::mem::take(&mut self.windows.get_mut(&wid)?.workers);
        let done = self.windows.get(&wid).map(|win| {
            let runs = self.showing.of(&self.panes, win, &list);
            act(&mut list, &runs)
        });
        self.windows.get_mut(&wid)?.workers = list;
        done
    }

    /// A key while the list has them: ↑ ↓ (⌃P ⌃N) go through it, Esc closes it,
    /// and the keys on its buttons do what those say. Other ⌘ shortcuts close it
    /// and do what they do without it.
    pub(in crate::app) fn workers_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent) {
        let Some(win) = self.windows.get(&wid) else { return };
        let (mods, room) = (win.mods, room(win));
        let held = Mods { cmd: mods.super_key(), shift: mods.shift_key(), alt: mods.alt_key(), ctrl: mods.control_key() };
        let ctrl = held.ctrl && !held.cmd;
        let step = match &event.logical_key {
            Key::Named(NamedKey::Escape) => return self.close_workers(wid),
            Key::Named(NamedKey::ArrowUp) => Some(-1),
            Key::Named(NamedKey::ArrowDown) => Some(1),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("p") => Some(-1),
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("n") => Some(1),
            _ => None,
        };
        if let Some(by) = step {
            self.with_list(wid, |list, runs| list.step(&swarmlist::rows(runs), by, room));
            return self.redraw(wid);
        }
        // By the letter on the key, whatever layout types there.
        let letter = input::shortcut_key(event, mods);
        let press = match &event.logical_key {
            Key::Named(NamedKey::Enter) => Some(Press::Enter),
            Key::Named(NamedKey::Backspace) => Some(Press::Backspace),
            Key::Named(_) => None,
            _ => letter.as_deref().map(Press::Char),
        };
        let deed = press.and_then(|press| swarmlist::deed(&self.deeds_in(wid), press, held));
        match deed {
            // Held down it is done once.
            Some(deed) if !event.repeat => self.swarm_deed(wid, deed),
            Some(_) => {}
            None if held.cmd && !matches!(event.logical_key, Key::Named(_)) => {
                if let Some(action) = cmd_action(event, mods) {
                    if action != Action::ToggleSwarm {
                        self.close_workers(wid);
                    }
                    self.run(event_loop, wid, action);
                }
            }
            None => {}
        }
    }

    /// What the list of window `wid` has buttons for now.
    fn deeds_in(&self, wid: WindowId) -> Vec<Deed> {
        self.windows.get(&wid).filter(|w| w.workers.open).map_or(Vec::new(), |win| win.workers.deeds(&self.runs_in(win), self.back_to(win).is_some()))
    }

    /// A click on row `lit`: it is lit, and one that was already is looked at.
    pub(in crate::app) fn workers_click(&mut self, wid: WindowId, lit: Lit) {
        let was = self.with_list(wid, |list, runs| {
            let was = list.is_lit(lit, &swarmlist::rows(runs));
            list.light(lit);
            was
        });
        let inspect = self.deeds_in(wid).into_iter().find(|deed| matches!(deed, Deed::Inspect(_)));
        match inspect.filter(|_| was == Some(true)) {
            Some(deed) => self.swarm_deed(wid, deed),
            None => self.redraw(wid),
        }
    }

    pub(in crate::app) fn workers_wheel(&mut self, wid: WindowId, delta: MouseScrollDelta) {
        let Some(win) = self.windows.get(&wid) else { return };
        let (room, row) = (room(win), f64::from(swarmlist::TASK_H * win.scale()));
        let moved = self.with_list(wid, |list, runs| {
            let by = match delta {
                MouseScrollDelta::LineDelta(_, y) => -y.round() as i32,
                MouseScrollDelta::PixelDelta(p) => wheel_steps(&mut list.scroll_px, -p.y, row),
            };
            list.scroll(&swarmlist::rows(runs), by as isize, room)
        });
        if moved == Some(true) {
            self.redraw(wid);
        }
    }

    /// Does `deed` as the person asks for it in window `wid`.
    pub(in crate::app) fn swarm_deed(&mut self, wid: WindowId, deed: Deed) {
        let page = |app: &App, session| app.swarm.page(session);
        match deed {
            Deed::Inspect(session) => {
                if let Some(page) = page(self, session) {
                    self.remember_place(wid);
                    self.close_workers(wid);
                    self.reveal_pane(page);
                }
            }
            Deed::TakeOver(session) => {
                if let Some(page) = page(self, session) {
                    self.on_page(page, browsing::Page::take_over);
                }
            }
            Deed::HandBack(session) => {
                if let Some(page) = page(self, session) {
                    self.act_on_page(webpanes::PageKey::HandBack, page);
                }
            }
            Deed::Keep(session) => {
                if let Some(page) = self.teardown().gives_page_away(session) {
                    self.web_redraw(page);
                    self.name_left_tab(page);
                }
            }
            Deed::Cancel(session) => {
                self.ends(session, (Outcome::Cancelled, Some("the person cancelled it".into())), Instant::now());
            }
            Deed::Pause(run) | Deed::Resume(run) => {
                // The person may do both, whoever paused it.
                let _ = self.swarm.pause(run, Pauser::Person, matches!(deed, Deed::Pause(_)));
            }
            Deed::Stop(run) => self.ask_stop_run(wid, run),
            Deed::Back => self.go_back(wid),
        }
        self.redraw(wid);
    }

    fn ask_stop_run(&mut self, wid: WindowId, run: RunId) {
        let name = self.swarm.name(run).unwrap_or_default().to_string();
        if let Some(prompt) = confirm::stop_run(&name, self.swarm.going(run).len()) {
            let window = self.windows.get(&wid).map(|w| w.window.clone());
            self.end_voice();
            self.draw(wid);
            if !confirm::ask(&prompt, window.as_deref()) {
                return;
            }
        }
        self.stop_run(run);
    }

    /// As `swarm close` does it, but for whom it is said to be.
    pub(super) fn stop_run(&mut self, run: RunId) {
        self.close_runs(&[run], "the person stopped the run", Instant::now());
    }

    /// Where the person is now, to come back to from the pages of a run; the
    /// place before that while they go from one page to the next.
    fn remember_place(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else { return };
        let Some(tab) = win.tabs.get(win.active) else { return };
        if !tab.tree.ids().iter().any(|&id| self.web(id).is_some_and(|w| w.session.is_some())) {
            let place = (tab.id, tab.focus);
            if let Some(win) = self.windows.get_mut(&wid) {
                win.came_from = Some(place);
            }
        }
    }

    /// The tab and the pane to go back to, and what the tab is called. `None`
    /// when the person is there, or it is gone.
    pub(super) fn back_to(&self, win: &Win) -> Option<(usize, u64, String)> {
        let (tab, pane) = win.came_from?;
        let at = win.tabs.iter().position(|t| t.id == tab).filter(|&at| at != win.active)?;
        let tab = &win.tabs[at];
        Some((at, if tab.tree.contains(pane) { pane } else { tab.focus }, self.tab_title(tab)))
    }

    fn go_back(&mut self, wid: WindowId) {
        let Some((_, pane, _)) = self.windows.get(&wid).and_then(|win| self.back_to(win)) else { return };
        self.close_workers(wid);
        if let Some(win) = self.windows.get_mut(&wid) {
            win.came_from = None;
        }
        self.reveal_pane(pane);
    }
}

/// How high the rows of the list of `win` may be together, in points, as it was
/// drawn last.
fn room(win: &Win) -> f32 {
    win.chrome.as_ref().map_or(f32::MAX, |(_, layout)| layout.workers_room)
}
