//! Pilot and the agents: which run in the panes, what is shown of a draft
//! before it goes, and putting it in the prompt of one. The rules are in
//! `crate::pilot::steps`; only `deliver` writes to a pane.

use super::*;
use crate::pilot::destination::{Held, Place, has_editor, labelled, recheck};
use crate::pilot::{Agent, Dest, Next, Part, Payload, Refused, Request, TextUse, To, Way, marking::Marking, payload};
use crate::voice::live::Live;
use nyx_pty::Fate;
use ui::pilotbar::{Button, Goes, Panel};

/// The agents.
impl App {
    /// Sees which agents run, now and then while a draft is open in `wid`:
    /// what the strip shows of them. Whatever is done with one looks anew. This
    /// goes with the frames of the window, so what the processes are is seen on
    /// another thread, and comes as `UserEvent::PilotAgents`.
    pub(in crate::app) fn see_agents(&mut self, wid: WindowId) {
        let Some(look) = self.pilot(wid).filter(|p| p.picks()).and_then(|p| p.look_due(Instant::now())) else {
            return;
        };
        let proxy = self.proxy.clone();
        look_apart(self.spots(wid), move |places| drop(proxy.send_event(UserEvent::PilotAgents(wid, look, places))));
    }

    /// Look number `look` for the agents, for the draft of `wid`, found
    /// `places`.
    pub(in crate::app) fn agents_came(&mut self, wid: WindowId, look: u64, places: &[Place]) {
        if self.pilot(wid).is_some_and(|p| p.agents_came(look, labelled(places), Instant::now())) {
            self.redraw(wid);
        }
    }

    /// Sees which run right now.
    pub(super) fn find_agents(&mut self, wid: WindowId, now: Instant) {
        let live: Vec<Place> = self.spots(wid).into_iter().filter_map(Spot::look).collect();
        if let Some(pilot) = self.pilot(wid) {
            pilot.agents_are(labelled(&live), now);
        }
    }

    /// The terminals of every window, those of `wid` first.
    fn spots(&self, wid: WindowId) -> Vec<Spot> {
        let mut wins: Vec<(&WindowId, &Win)> = self.windows.iter().collect();
        wins.sort_by_key(|(id, w)| (**id != wid, std::cmp::Reverse(w.recency())));
        let mut spots = Vec::new();
        for (window, (_, win)) in wins.into_iter().enumerate() {
            for (tab, t) in win.tabs.iter().enumerate() {
                for (pane, id) in t.tree.ids().into_iter().enumerate() {
                    let at = [window + 1, tab + 1, pane + 1];
                    spots.extend(self.panes.get(&id).and_then(|p| Spot::of(p, t.name.as_deref(), at)));
                }
            }
        }
        spots
    }

    /// The person chose an agent from the menu.
    pub(in crate::app) fn choose_agent(&mut self, wid: WindowId, agent: Agent) {
        if let Some(pilot) = self.pilot(wid) {
            pilot.choose(agent);
            pilot.set_keys(Keys::Held);
            self.redraw(wid);
        }
    }
}

/// From the draft to the prompt.
impl App {
    pub(super) fn pilot_button(&mut self, wid: WindowId, button: Button) {
        match button {
            Button::To => {
                self.settle_pilot(wid);
                self.pilot(wid).map(Pilot::uncover);
                self.find_agents(wid, Instant::now());
                self.open_popup(wid, Hit::PilotButton(Button::To));
            }
            Button::Insert => self.pilot_next(wid),
            Button::Copy => self.copy_pilot(wid),
            Button::Done => {
                self.settle_pilot(wid);
                self.pilot(wid).map(Pilot::uncover);
            }
            Button::Restore => {
                self.end_pilot_composition(wid);
                if let Some((pilot, on)) = self.windows.get_mut(&wid).and_then(|w| w.pointing(&self.panes)) {
                    restore_in(pilot, on);
                }
            }
        }
    }

    /// Return, or the button: all of the draft shows, and once it does it
    /// goes in the prompt of the agent. The person sends it there. Words that
    /// are being said come first: then it shows once they are there.
    pub(super) fn pilot_next(&mut self, wid: WindowId) {
        self.settle_pilot(wid);
        if self.words_first(wid) {
            return;
        }
        let now = Instant::now();
        self.find_agents(wid, now);
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let shown = win.chrome.as_ref().is_some_and(|(_, layout)| layout.pilot_rows.is_some());
        let Some((pilot, on)) = win.pointing(&self.panes) else {
            return;
        };
        let proxy = self.proxy.clone();
        let told = move || drop(proxy.send_event(UserEvent::PilotWent(wid)));
        let did = next_in(pilot, on, now, shown, told);
        let to = pilot.given().or_else(|| pilot.reviewed().map(|review| review.to())).map(|to| to.agent.pane);
        if let (Some(to), Next::Given | Next::Goes) = (to, did) {
            self.end_words_to(to);
        }
        match did {
            Next::Choose => self.open_popup(wid, Hit::PilotButton(Button::To)),
            Next::Given => self.pilot_given(wid),
            Next::Goes => self.sync_voice(),
            Next::Nothing | Next::Review | Next::Refused(_) => {}
        }
        self.redraw(wid);
    }

    /// It is known what became of a draft of `wid` that was on its way. Pilot may
    /// be closed by now: then it is there again with a draft that arrived, as what
    /// the agent points back at is in it, and else it is said why not.
    pub(in crate::app) fn pilot_went(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get_mut(&wid) else {
            return;
        };
        let did = match &mut win.pilot {
            Some(pilot) => went_in(pilot, &self.panes, Instant::now(), &mut self.voice_live),
            none => came_apart(none, &mut win.pilot_apart, &self.panes, Instant::now(), &mut self.voice_live).and_then(|came| came.map_err(|why| self.say(why)).ok()),
        };
        let Some(did) = did else {
            return;
        };
        if did == Next::Given {
            self.pilot_given(wid);
        }
        self.redraw(wid);
    }

    /// The same for each draft that is on its way, before words are typed: a draft
    /// that came back took those before with it.
    pub(in crate::app) fn pilots_went(&mut self) {
        let goes = |w: &Win| w.pilot.iter().chain(&w.pilot_apart).any(Pilot::goes);
        let wids: Vec<WindowId> = self.windows.iter().filter(|(_, w)| goes(w)).map(|(&wid, _)| wid).collect();
        wids.into_iter().for_each(|wid| self.pilot_went(wid));
    }

    /// The draft of `wid` is with an agent.
    fn pilot_given(&mut self, wid: WindowId) {
        self.replace_requests(wid);
        self.sync_voice();
        // The keys and the mouse are the panes' again.
        self.pilot_icon(wid);
        self.update_link_hover(wid);
    }

    /// A Return too many for that, from anywhere in the window: it does
    /// nothing, however long it is held. False when `event` is another key.
    pub(in crate::app) fn pilot_bounce(&mut self, wid: WindowId, event: &KeyEvent) -> bool {
        let bounces = event.logical_key == Key::Named(NamedKey::Enter) && self.pilot(wid).is_some_and(|p| p.bounced(Instant::now()));
        if bounces {
            self.held.is_pilots();
        }
        bounces
    }

    /// All of the draft goes to the clipboard, and stays.
    pub(super) fn copy_pilot(&mut self, wid: WindowId) {
        self.settle_pilot(wid);
        if let Some((pilot, on)) = self.windows.get_mut(&wid).and_then(|w| w.pointing(&self.panes)) {
            catch_up(pilot, on, Instant::now());
        }
        let Some(text) = self.pilot(wid).map(|p| p.payload()).filter(|t| !t.is_empty()) else {
            return;
        };
        self.set_clipboard(text.text().into());
        self.say("Copied as plain text".into());
    }

    /// What is composed in a field of Pilot counts as typed.
    pub(super) fn settle_pilot(&mut self, wid: WindowId) {
        if self.pilot(wid).is_some_and(Pilot::settle)
            && let Some(win) = self.windows.get(&wid)
        {
            // As in `end_composition`: the input method starts anew.
            win.window.set_ime_allowed(false);
            win.window.set_ime_allowed(true);
            win.window.request_redraw();
        }
    }

    /// The wheel over what lies over the panes; false when nothing does.
    pub(in crate::app) fn pilot_wheel(&mut self, wid: WindowId, delta: MouseScrollDelta) -> bool {
        let scale = self.windows.get(&wid).map_or(1.0, |w| w.scale() as f64);
        let Some(pilot) = self.pilot(wid).filter(|p| p.covers()) else {
            return false;
        };
        let Some(px) = pilot.wheel() else {
            return true;
        };
        let rows = match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                *px = 0.0;
                -y.round() as i32
            }
            MouseScrollDelta::PixelDelta(p) => wheel_steps(px, -p.y, ui::pilotbar::LINE as f64 * scale),
        };
        self.scroll_pilot(wid, rows as isize);
        true
    }

    pub(super) fn scroll_pilot(&mut self, wid: WindowId, by: isize) {
        let rows = self.windows.get(&wid).and_then(|w| w.chrome.as_ref()).and_then(|(_, layout)| layout.pilot_rows);
        if let Some(rows) = rows
            && self.pilot(wid).is_some_and(|p| p.scroll(by, rows))
        {
            self.redraw(wid);
        }
    }
}

/// The text of a target, while it is changed.
impl App {
    /// A key; false when no text is changed.
    pub(super) fn pilot_text_key(&mut self, event_loop: &ActiveEventLoop, wid: WindowId, event: &KeyEvent, mods: ModifiersState) -> bool {
        let Some(pilot) = self.pilot(wid).filter(|p| p.changing().is_some()) else {
            return false;
        };
        let (key, cmd) = (git_key_of(event, mods), mods.super_key());
        let m = sidebar_menu::Mods { cmd, shift: mods.shift_key(), alt: mods.alt_key(), ctrl: mods.control_key() };
        if key == gitpanel::Key::Escape || (cmd && key == gitpanel::Key::Enter) {
            pilot.uncover();
            self.redraw(wid);
            return true;
        }
        match pilot.text_key(&key, m) {
            TextUse::Changed => {}
            TextUse::Paste => {
                let text = self.clipboard_text();
                if let Some(pilot) = self.pilot(wid) {
                    pilot.insert_text(&text);
                }
            }
            TextUse::Pass => {
                if let Some(action) = cmd_action(event, mods).filter(|_| cmd) {
                    self.run(event_loop, wid, action);
                }
            }
        }
        self.redraw(wid);
        true
    }
}

/// Where `pilot` sends its draft, for the strip.
pub(super) fn goes(pilot: &Pilot) -> Goes {
    let is = |d: &Dest| (d.agent.job.kind, d.label.clone());
    if let Some((kind, label)) = pilot.given().map(is) {
        return Goes::Given(kind, label);
    }
    match pilot.to() {
        To::Nobody => Goes::Nobody,
        To::Ask => Goes::Ask,
        To::One(dest) => {
            let (kind, label) = is(dest);
            Goes::To(kind, label)
        }
        To::Gone(dest) => Goes::Gone(dest.label.clone()),
    }
}

/// What `pilot` has over the panes.
pub(super) fn panel(pilot: &Pilot) -> Option<Panel> {
    if let Some((part, field)) = pilot.changing() {
        let changed = match part {
            Part::Target(slot) => pilot.target(slot).is_some_and(Target::changed),
            Part::Request => pilot.request().is_some_and(Request::changed),
        };
        return Some(Panel::Change { part, field: field.clone(), changed });
    }
    let review = pilot.reviewed()?;
    let to = review.to();
    Some(Panel::Review {
        text: review.text().text().into(),
        kind: to.agent.job.kind,
        to: to.label.clone(),
        refused: review.refused().map(|why| (why.says(), why.may_pass())),
        part: review.is_there_in_part(),
        goes: review.goes(),
        top: review.top(),
    })
}

/// The text of a target as it is shared, for its chip.
pub(super) fn share(slot: Slot, target: &Target) -> Share {
    let (text, note) = payload::quoted(&target.excerpt);
    Share { slot, text, note, around: target.around(), views: Vec::new() }
}

/// The name of the tab an agent is in, else of the directory it works in.
pub(in crate::app) fn project_of(tab: Option<&str>, cwd: Option<&Path>, home: Option<&Path>) -> String {
    let dir = || match cwd {
        Some(dir) if Some(dir) == home => "~".into(),
        Some(dir) => dir.file_name().map_or_else(|| "/".into(), |name| name.to_string_lossy().into_owned()),
        None => String::new(),
    };
    status::clean(&tab.map_or_else(dir, String::from))
}

/// A terminal where an agent may run, with all that is to be known of it that
/// only the window's thread knows.
pub(in crate::app) struct Spot {
    pane: u64,
    held: Held,
    /// The name of its tab.
    name: Option<String>,
    /// Where it was last known to work.
    cwd: Option<PathBuf>,
    /// The numbers of its window, its tab and its pane.
    at: [usize; 3],
}

impl Spot {
    pub(in crate::app) fn of(pane: &Pane, name: Option<&str>, at: [usize; 3]) -> Option<Spot> {
        if pane.ended || pane.web.is_some() {
            return None;
        }
        Some(Spot { pane: pane.id, held: Held::of(&pane.pty)?, name: name.map(String::from), cwd: pane.cwd.clone(), at })
    }

    /// The agent that is there. Asks the system about each process that has the
    /// terminal.
    pub(in crate::app) fn look(self) -> Option<Place> {
        let agent = Agent { pane: self.pane, job: self.held.job()? };
        let project = project_of(self.name.as_deref(), self.held.cwd().or(self.cwd).as_deref(), tabs::home());
        let [window, tab, pane] = self.at;
        Some(Place { agent, project, window, tab, pane })
    }
}

/// Looks for the agents in `spots` on a thread of its own, and has that `tell`
/// where they are. If there can be none, nothing is told, and there is another
/// look later (see `Pilot::look_due`).
pub(in crate::app) fn look_apart(spots: Vec<Spot>, tell: impl FnOnce(Vec<Place>) + Send + 'static) {
    let look = move || tell(spots.into_iter().filter_map(Spot::look).collect());
    let _ = std::thread::Builder::new().name("nyx-pilot-agents".into()).spawn(look);
}

/// The agent that runs in `pane` now, where a person would type to it.
#[cfg(test)]
pub(in crate::app) fn agent_in(pane: &Pane) -> Option<Agent> {
    if pane.ended || pane.web.is_some() {
        return None;
    }
    Some(Agent { pane: pane.id, job: crate::pilot::destination::job_in(&pane.pty)? })
}

/// Has the draft of `pilot` say what is so at `now`, before it is shown and
/// before it goes: where its targets are, and how the findings are that it asks to
/// repair. They can have changed when its text could not be made again, as while
/// something was composed.
fn catch_up(pilot: &mut Pilot, on: Surfaces, now: Instant) {
    sources::follow_in(pilot, on, now);
    if let Some(git) = on.git {
        repair::bring_up(pilot, git.panel);
    }
}

/// What the person changed is as it was picked again, or as it was made: a request
/// to repair findings as it would be made of them now.
pub(in crate::app) fn restore_in(pilot: &mut Pilot, on: Surfaces) {
    pilot.restore();
    if let Some(git) = on.git {
        repair::bring_up(pilot, git.panel);
    }
}

/// What Return does with the draft of `pilot`: whichever pane has the focus,
/// the one the draft is for gets it. What it points at may have moved since
/// it was shown: then it shows again. `told` is called, on another thread,
/// when there is something for `went_in` to see.
pub(in crate::app) fn next_in(pilot: &mut Pilot, on: Surfaces, now: Instant, shown: bool, told: impl FnOnce() + Send + 'static) -> Next {
    catch_up(pilot, on, now);
    pilot.next(now, shown, |to, text| deliver(on.panes.get(&to.agent.pane), to.agent, text, told))
}

/// What became of the draft of `pilot` that was on its way, once that is
/// known. `live`, what is typed of the words being said, goes with one that was
/// taken back, as all that was typed after it.
pub(in crate::app) fn went_in(pilot: &mut Pilot, panes: &HashMap<u64, Pane>, now: Instant, live: &mut Option<Live>) -> Option<Next> {
    let did = pilot.went(now, |to, why| match panes.get(&to.agent.pane).filter(|p| !p.ended) {
        None => Refused::Closed,
        // It was taken back as the agent left: how it did is seen now.
        Some(pane) => recheck(&pane.pty, to.agent.job).err().filter(|now| !matches!(now, Refused::Busy | Refused::Starting)).unwrap_or(why),
    });
    if let (Some(Next::Refused(_)), Some(review), Some(live)) = (did, pilot.reviewed(), live) {
        live.dropped_in(review.to().agent.pane);
    }
    did
}

/// The same for the draft `apart`, whose Pilot was closed meanwhile. One that is
/// with the agent is in `pilot` again; one that is not stays where it is, for when
/// Pilot opens the next time, and what to say of it comes back.
pub(in crate::app) fn came_apart(pilot: &mut Option<Pilot>, apart: &mut Option<Pilot>, panes: &HashMap<u64, Pane>, now: Instant, live: &mut Option<Live>) -> Option<Result<Next, String>> {
    let draft = apart.as_mut()?;
    let did = went_in(draft, panes, now, live)?;
    if let (Next::Refused(why), Some(review)) = (did, draft.reviewed()) {
        let part = if review.is_there_in_part() { ", and a part of the draft is in its prompt already" } else { "" };
        return Some(Err(format!("Not inserted: {} {}{part}. ⇧⌘P has the draft", review.to().label, why.says())));
    }
    *pilot = apart.take();
    Some(Ok(did))
}

/// Puts `text` in the prompt of the agent `to`, wherever the focus is: as one
/// pasted text, with no Return in it or after it. Nothing is written when
/// `to` does not have the terminal of `pane` any more, or did not ask to be
/// told pasted text from typed. It goes a line at a time and to that process
/// alone (`nyx_pty::Pty::write_to`): what it leaves unread as it ends, as it
/// says that it takes no more or as an editor opens, does not go to its shell
/// or to that. When it has a part by then, it gets the end of the paste once it
/// takes such text again, before what is typed: else that would go on with it.
/// What was typed there after it goes with what is taken back: a Return would
/// send a part of it, or what was in the prompt before.
pub(in crate::app) fn deliver(pane: Option<&Pane>, to: Agent, text: &Payload, told: impl FnOnce() + Send + 'static) -> Result<Way, Refused> {
    let pane = pane.filter(|p| p.id == to.pane && !p.ended && p.web.is_none()).ok_or(Refused::Closed)?;
    // Held until it is written: what the program asked for does not change
    // meanwhile.
    let mut guard = pane.term.lock();
    recheck(&pane.pty, to.job)?;
    let mode = guard.term.mode();
    if input::editor_mode(mode) {
        return Err(Refused::Editor);
    }
    if !mode.contains(TermMode::BRACKETED_PASTE) {
        return Err(Refused::Unmarked);
    }
    // The screen has what was read of its output by now. The rest may say
    // that it takes no more, or be of an editor: that draws before it reads.
    let mut marking = Marking::default();
    let takes = move |printed: &[u8]| marking.stays(printed) && !has_editor(to.job);
    let (text, end) = (input::paste(text.text(), TermMode::BRACKETED_PASTE), input::PASTE_END.as_bytes());
    let sent = pane.pty.write_to(to.job.reader(), text, end, takes, told).map_err(|why| match why {
        nyx_pty::WriteError::Closed => Refused::Closed,
        nyx_pty::WriteError::Full => Refused::Busy,
    })?;
    pane.kept.typed.borrow_mut().put_text();
    // Its prompt shows, for the person to send it.
    guard.term.scroll_display(Scroll::Bottom);
    let whole = sent.clone();
    let way = Way::new(move || {
        Some(match whole.fate()? {
            Fate::Read => Ok(()),
            Fate::Left => Err(Refused::Ended),
            Fate::Declined => Err(Refused::Unmarked),
            Fate::Unread => Err(Refused::Busy),
        })
    });
    Ok(way.leaving(move || sent.is_there_in_part()))
}

#[cfg(test)]
pub(super) mod tests;
