//! What is said while Pilot is open. While its instruction has the keys the
//! words are the draft's, and no pane, page or field gets any of them; while
//! it has not, voice is as it is without Pilot (`crate::app::voice`). What a
//! draft does with them is in `crate::pilot::voice`.

use super::*;
use crate::voice::hold::{FnKey, Talk};
use crate::voice::{Do, Mode, Voice};
use nyx_voice::Event;

/// Fn, ⇧⌘M and the control.
impl App {
    /// The window whose draft takes what is said now.
    fn draft_here(&self) -> Option<WindowId> {
        let wid = self.windows.iter().find(|(_, w)| w.focused).map(|(&id, _)| id)?;
        (self.words_go(wid) == Some(held::Taker::Pilot)).then_some(wid)
    }

    /// The microphone is on for a draft.
    pub(in crate::app) fn dictating(&self) -> bool {
        self.windows.values().filter_map(|w| w.pilot.as_ref()).any(Pilot::talks)
    }

    /// Fn has been held long enough. Whether a draft takes what is said: with
    /// nothing pinned, what is under the pointer is its target from now on.
    pub(in crate::app) fn hold_dictation(&mut self) -> bool {
        let Some(wid) = self.draft_here() else {
            return false;
        };
        // While voice is on hands-free, Fn does nothing special.
        if !self.dictating() {
            self.lock_hovered(wid);
            self.dictate(wid, Mode::Held);
        }
        true
    }

    /// ⇧⌘M, or the menu. Whether it was for a draft.
    pub(in crate::app) fn toggle_dictation(&mut self) -> bool {
        self.sync_voice();
        let Some(wid) = self.draft_here() else {
            return false;
        };
        if self.dictating() {
            self.end_dictation();
        } else {
            self.dictate(wid, Mode::Free);
        }
        true
    }

    fn dictate(&mut self, wid: WindowId, mode: Mode) {
        // What is composed was typed before what is said.
        self.settle_pilot(wid);
        let id = self.voice.number();
        if let Some(what) = self.pilot(wid).map(|p| p.listen(id, mode)) {
            self.do_voice(what);
        }
    }

    /// Fn was let go, or was no hold.
    pub(in crate::app) fn let_go_dictation(&mut self, talk: Talk) {
        self.each_draft(|pilot, now| pilot.let_go(talk, now));
    }

    /// The microphone goes off. The last words still come.
    pub(in crate::app) fn end_dictation(&mut self) {
        self.each_draft(Pilot::hang_up);
    }

    fn each_draft(&mut self, what: impl Fn(&mut Pilot, Instant) -> Do) {
        let now = Instant::now();
        let does: Vec<Do> = self.windows.values_mut().filter_map(|w| w.pilot.as_mut()).map(|p| what(p, now)).collect();
        does.into_iter().for_each(|what| self.do_voice(what));
    }

    /// The control is pressed: as Fn, until it is let go. Voice that is on
    /// goes off.
    pub(super) fn press_talk(&mut self, wid: WindowId) {
        if self.dictating() {
            self.end_dictation();
        } else if let Some(win) = self.windows.get_mut(&wid) {
            win.drag = Some(Drag::Talk);
            self.talk_pressed = true;
            self.fn_key(FnKey::Down, Instant::now());
        }
    }

    /// Esc, or the control: what is being said is dropped, and nothing else.
    /// False when nothing was.
    pub(super) fn hush_pilot(&mut self, wid: WindowId) -> bool {
        let Some(what) = self.pilot(wid).and_then(|p| p.hush(Instant::now())) else {
            return false;
        };
        self.do_voice(what);
        self.redraw(wid);
        true
    }

    /// Return: the words that are being said come first. Whether it waits for
    /// them.
    pub(super) fn words_first(&mut self, wid: WindowId) -> bool {
        let Some((what, waits)) = self.pilot(wid).map(|p| p.words_first(Instant::now())) else {
            return false;
        };
        self.do_voice(what);
        self.redraw(wid);
        waits
    }

    /// What the pointer is over is pinned as A, without a click, while
    /// nothing is.
    fn lock_hovered(&mut self, wid: WindowId) {
        let Some(win) = self.windows.get(&wid) else {
            return;
        };
        let (at, metrics, pos) = (self.pilot_pane(win), win.metrics, win.pos());
        if let Some((id, area)) = at
            && let Some(pilot) = self.windows.get_mut(&wid).and_then(|w| w.pilot.as_mut())
            && let Some(pane) = self.panes.get(&id)
        {
            lock_in(pilot, pane, area, metrics, pos);
        }
    }
}

/// Where the words go.
impl App {
    /// Sees to it that what is said goes where it is meant to, whatever moved
    /// the keys, closed a pane or gave the draft away since. Called before
    /// anything is done with voice, and before the app waits.
    pub(in crate::app) fn sync_voice(&mut self) {
        let here = self.draft_here();
        if here.is_some() {
            // What is typed in a terminal of what was being said stays so.
            self.voice_live = None;
        }
        let panes = &self.panes;
        let drafts = self.windows.iter_mut().filter_map(|(&wid, w)| {
            let focus = w.tabs.get(w.active).map(|t| t.focus);
            Some((wid, w.pilot.as_mut()?, focus))
        });
        let does = turn_in(drafts, here, &mut self.voice, self.voice_session.is_some(), |id| panes.contains_key(&id), Instant::now());
        does.into_iter().for_each(|what| self.do_voice(what));
    }

    /// Session `id` tells `event`: a draft that it is for takes it, else it is
    /// given back.
    pub(in crate::app) fn heard_by_draft(&mut self, id: u64, event: Event) -> Option<Event> {
        self.sync_voice();
        let drafts = self.windows.iter_mut().filter_map(|(&wid, w)| Some((wid, w.pilot.as_mut()?)));
        let (wid, heard) = match heard_in(drafts, id, event, Instant::now()) {
            Ok(heard) => heard,
            Err(event) => return Some(event),
        };
        self.do_voice(heard.does);
        if let Some(says) = heard.says {
            self.say(says);
        }
        // One that ended by itself lets go of the microphone.
        self.sync_voice();
        self.redraw(wid);
        self.update_ime_area(wid);
        if heard.next {
            self.pilot_next(wid);
        }
        None
    }

    /// What is due of the words, and when to come back.
    pub(in crate::app) fn dictation_due(&mut self, now: Instant) -> Option<Instant> {
        // However the press on the control ended.
        let pressed = self.windows.values().any(|w| matches!(w.drag, Some(Drag::Talk)));
        if !pressed && std::mem::take(&mut self.talk_pressed) {
            self.fn_key(FnKey::Up, now);
        }
        self.sync_voice();
        let mut next: Option<Instant> = None;
        for win in self.windows.values_mut() {
            let Some((late, at)) = win.pilot.as_mut().map(|p| p.forget_late(now)) else {
                continue;
            };
            if late {
                win.window.request_redraw();
            }
            next = next.into_iter().chain(at).min();
        }
        next
    }
}

/// What to do about the microphone for what is said to go where it is meant
/// to, in order. `drafts` are those of all windows, with the pane that has the
/// focus there; `here` is the one that has the keys; `mic` tells that a
/// session runs, and `lives` whether a pane is there.
///
/// - A draft that has not the keys, whose text of a target is changed, or
///   that lost a pane, is not listened for. What was said to it still comes.
/// - Where a draft has the keys, what was said before to a pane goes nowhere
///   any more. Voice that is on hands-free starts anew, for the draft.
/// - A session that nobody listens to ends: its draft was closed, or given.
pub(in crate::app) fn turn_in<'a, K: PartialEq>(
    drafts: impl Iterator<Item = (K, &'a mut Pilot, Option<u64>)>,
    here: Option<K>,
    voice: &mut Voice,
    mic: bool,
    lives: impl Fn(u64) -> bool,
    now: Instant,
) -> Vec<Do> {
    let mut does = Vec::new();
    let mut talks = false;
    for (key, pilot, focus) in drafts {
        let (has, lost) = (here.as_ref() == Some(&key), pilot.lost_pane(focus, &lives));
        if !has || lost || !pilot.writes() {
            does.push(pilot.hang_up(now));
        }
        if has {
            let was = voice.leave();
            does.extend(was.map(|_| Do::Stop));
            if was == Some(Mode::Free) {
                does.push(pilot.listen(voice.number(), Mode::Free));
            }
        }
        talks |= pilot.talks();
    }
    does.retain(|what| *what != Do::Nothing);
    if mic && !talks && !voice.on() && does.is_empty() {
        does.push(Do::Stop);
    }
    does
}

/// Gives `event` to the one of `drafts` that session `id` is for: which it is,
/// and what came of it. Back when it is for none.
pub(in crate::app) fn heard_in<'a, K>(mut drafts: impl Iterator<Item = (K, &'a mut Pilot)>, id: u64, event: Event, now: Instant) -> Result<(K, Heard), Event> {
    drafts.find_map(|(key, pilot)| Some((key, pilot.hear(id, event.clone(), now)?))).ok_or(event)
}

/// Pins what is at `pos` in `pane`, which `area` shows, if a click there would
/// and nothing is pinned yet.
pub(in crate::app) fn lock_in(pilot: &mut Pilot, pane: &Pane, area: Rect, metrics: CellMetrics, pos: (f32, f32)) -> Option<Picked> {
    if pilot.targets().next().is_some() {
        return None;
    }
    over_in(pilot, pane, area, metrics, pos)?;
    Some(pick_in(pilot, pane, metrics, pos))
}

#[cfg(test)]
mod tests;
